//! V0 smoke test: train a small CNN to locate a bright square, on GPU or CPU.

use std::time::Instant;

use burn::nn::conv::{Conv2d, Conv2dConfig};
use burn::nn::PaddingConfig2d;
use burn::optim::{AdamConfig, GradientsParams};
use burn::prelude::*;
use burn::tensor::activation::{relu, sigmoid};
use burn::tensor::Distribution;

#[derive(Module, Debug)]
struct Net {
    a: Conv2d,
    b: Conv2d,
    head: Conv2d,
}

impl Net {
    fn new(device: &Device) -> Self {
        let conv = |input, output| {
            Conv2dConfig::new([input, output], [3, 3])
                .with_padding(PaddingConfig2d::Same)
                .init(device)
        };
        Self {
            a: conv(3, 32),
            b: conv(32, 32),
            head: conv(32, 1),
        }
    }

    fn forward(&self, x: Tensor<4>) -> Tensor<4> {
        sigmoid(
            self.head
                .forward(relu(self.b.forward(relu(self.a.forward(x))))),
        )
    }
}

/// Noise images with one bright 8x8 square; the target is that square's mask.
fn batch(device: &Device, n: usize, step: usize) -> (Tensor<4>, Tensor<4>) {
    let size = 64;
    let mut image = vec![0.0f32; n * 3 * size * size];
    let mut mask = vec![0.0f32; n * size * size];
    for i in 0..n {
        let x0 = (i * 7 + step * 13) % (size - 8);
        let y0 = (i * 11 + step * 5) % (size - 8);
        for y in y0..y0 + 8 {
            for x in x0..x0 + 8 {
                mask[i * size * size + y * size + x] = 1.0;
                for c in 0..3 {
                    image[((i * 3 + c) * size + y) * size + x] = 1.0;
                }
            }
        }
    }
    let noise = Tensor::<4>::random([n, 3, size, size], Distribution::Uniform(0.0, 0.5), device);
    let image = Tensor::<1>::from_floats(image.as_slice(), device).reshape([n, 3, size, size]);
    let mask = Tensor::<1>::from_floats(mask.as_slice(), device).reshape([n, 1, size, size]);
    (image + noise, mask)
}

fn train(device: Device) -> Result<(), String> {
    let mut model = Net::new(&device);
    let mut optim = AdamConfig::new().init();
    let start = Instant::now();
    let mut last = f64::NAN;
    for step in 0..200 {
        let (x, y) = batch(&device, 32, step);
        // Positive pixels are 1.6% of the image; weight them so "all background"
        // is not a minimum.
        let p = model.forward(x);
        let weight = y.clone() * 30.0 + 1.0;
        let loss = ((p.clone() - y.clone()).powf_scalar(2.0) * weight).mean();
        let hit = p.greater_elem(0.5).float();
        let inter = (hit.clone() * y.clone()).sum().into_scalar::<f32>() as f64;
        let union = (hit + y).clamp(0.0, 1.0).sum().into_scalar::<f32>() as f64;
        last = inter / union.max(1.0);
        let grads = GradientsParams::from_grads(loss.backward(), &model);
        model = optim.step(1e-3, model, grads);
        if step % 50 == 0 {
            println!("step {step}: IoU {last:.3}");
        }
    }
    println!(
        "200 steps of batch 32 at 64x64 in {:.2} s; final IoU {last:.3}",
        start.elapsed().as_secs_f64()
    );
    if last > 0.8 {
        Ok(())
    } else {
        Err(format!(
            "smoke training did not localise the square (IoU {last:.3})"
        ))
    }
}

pub fn run(target: &str) -> Result<(), String> {
    match target {
        "gpu" => train(Device::cuda(0).autodiff()),
        "cpu" => train(Device::flex().autodiff()),
        _ => Err("smoke target must be gpu or cpu".to_owned()),
    }
}

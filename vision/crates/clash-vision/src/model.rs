//! CenterNet-style building detector.
//!
//! Encoder to 1/16 resolution, decoder back to 1/4 with skip connections, then
//! two heads at stride 4: a sigmoid heatmap per class (peaks at footprint
//! centres) and a 2-channel sub-cell offset. Fully convolutional, so the same
//! weights run on any frame size divisible by 16.

use burn::nn::conv::{Conv2d, Conv2dConfig, ConvTranspose2d, ConvTranspose2dConfig};
use burn::nn::{BatchNorm, BatchNormConfig, PaddingConfig2d};
use burn::prelude::*;
use burn::tensor::activation::{relu, sigmoid};

#[derive(Module, Debug)]
struct ConvBn {
    conv: Conv2d,
    bn: BatchNorm,
}

impl ConvBn {
    fn new(input: usize, output: usize, stride: usize, device: &Device) -> Self {
        Self {
            conv: Conv2dConfig::new([input, output], [3, 3])
                .with_stride([stride, stride])
                .with_padding(PaddingConfig2d::Explicit(1, 1, 1, 1))
                .with_bias(false)
                .init(device),
            bn: BatchNormConfig::new(output).init(device),
        }
    }

    fn forward(&self, x: Tensor<4>) -> Tensor<4> {
        relu(self.bn.forward(self.conv.forward(x)))
    }
}

#[derive(Module, Debug)]
struct Up {
    up: ConvTranspose2d,
    bn: BatchNorm,
    fuse: ConvBn,
}

impl Up {
    fn new(input: usize, output: usize, device: &Device) -> Self {
        Self {
            up: ConvTranspose2dConfig::new([input, output], [2, 2])
                .with_stride([2, 2])
                .with_bias(false)
                .init(device),
            bn: BatchNormConfig::new(output).init(device),
            fuse: ConvBn::new(output, output, 1, device),
        }
    }

    fn forward(&self, x: Tensor<4>, skip: Tensor<4>) -> Tensor<4> {
        self.fuse
            .forward(relu(self.bn.forward(self.up.forward(x))) + skip)
    }
}

#[derive(Module, Debug)]
pub struct Detector {
    stem: ConvBn,
    down4a: ConvBn,
    down4b: ConvBn,
    down8a: ConvBn,
    down8b: ConvBn,
    down16a: ConvBn,
    down16b: ConvBn,
    down16c: ConvBn,
    up8: Up,
    up4: Up,
    head: ConvBn,
    heatmap: Conv2d,
    offset: Conv2d,
}

impl Detector {
    pub fn new(classes: usize, device: &Device) -> Self {
        Self {
            stem: ConvBn::new(3, 32, 2, device),
            down4a: ConvBn::new(32, 64, 2, device),
            down4b: ConvBn::new(64, 64, 1, device),
            down8a: ConvBn::new(64, 128, 2, device),
            down8b: ConvBn::new(128, 128, 1, device),
            down16a: ConvBn::new(128, 256, 2, device),
            down16b: ConvBn::new(256, 256, 1, device),
            down16c: ConvBn::new(256, 256, 1, device),
            up8: Up::new(256, 128, device),
            up4: Up::new(128, 64, device),
            head: ConvBn::new(64, 64, 1, device),
            heatmap: Conv2dConfig::new([64, classes], [1, 1]).init(device),
            offset: Conv2dConfig::new([64, 2], [1, 1]).init(device),
        }
    }

    /// The 64-channel stride-4 feature map the heads read from.
    pub fn features(&self, x: Tensor<4>) -> Tensor<4> {
        let x = self.stem.forward(x);
        let s4 = self.down4b.forward(self.down4a.forward(x));
        let s8 = self.down8b.forward(self.down8a.forward(s4.clone()));
        let s16 = self
            .down16c
            .forward(self.down16b.forward(self.down16a.forward(s8.clone())));
        let x = self.up8.forward(s16, s8);
        self.head.forward(self.up4.forward(x, s4))
    }

    /// Returns (heatmap probabilities [N, C, H/4, W/4], offsets [N, 2, H/4, W/4]).
    pub fn forward(&self, x: Tensor<4>) -> (Tensor<4>, Tensor<4>) {
        let x = self.stem.forward(x);
        let s4 = self.down4b.forward(self.down4a.forward(x));
        let s8 = self.down8b.forward(self.down8a.forward(s4.clone()));
        let s16 = self
            .down16c
            .forward(self.down16b.forward(self.down16a.forward(s8.clone())));
        let x = self.up8.forward(s16, s8);
        let x = self.head.forward(self.up4.forward(x, s4));
        // The -2.19 shift starts every class near a 10% prior, which keeps the
        // early focal loss stable (CenterNet initialisation).
        let logits = self.heatmap.forward(x.clone()).sub_scalar(2.19);
        (sigmoid(logits), self.offset.forward(x))
    }
}

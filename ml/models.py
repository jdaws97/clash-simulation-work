"""Clash-Lab v3 RTX 4090 PyTorch Neural Models:
  1. Th17DefenseCriticNet:
     Multi-Army Residual-Skip SE-ResNet + FiLM + 4-Channel 44x44 UNet Spatial
     Traffic/Failure-Heatmap Decoder. Trained in bf16 with exact 8x D4 dihedral
     symmetry, predicting:
       - Per-army 3-star probabilities across TH17 War + TH18/19 CWL Dip armies
       - War/CWL Minimax composite score & worst-case / top-3 / dip metrics
       - 4x 44x44 spatial heatmaps [ground_heat, air_heat, 3star_failure_heat, tome_expiry_heat]
  2. VisibleScoutAttackerNet:
     Strict Visible-Only (planes 0 through 31 and 33 — ZERO hidden traps/Teslas/CC!)
     24-Hour-Scout Neural Attacker Policy. Predicts:
       - Per-army counter-army 3-star probability (counter-army selector)
       - Per-army optimal entry vector (cos theta, sin theta) with fixed tempo
     Trained via advantage-weighted behavioral cloning + D4 exact angle equivariance!
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Tuple

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

SIDE = 44
# Keep the full layout format stable. Channel 32 is the Hidden Tesla.
SCOUT_PLANES = (*range(32), 33)
VISIBLE_CHANNELS = len(SCOUT_PLANES)


def scout_input(layouts: np.ndarray) -> np.ndarray:
    """Only public planes, including the Giga Bomb, for training and inference."""
    return np.ascontiguousarray(np.take(layouts, SCOUT_PLANES, axis=1))

FULL_CHANNELS = 44
SCALAR_DIM = 36
HEATMAP_CHANNELS = 4
SUMMARY_DIM = 6  # [composite/300, th17_worst_3*, th17_top3_3*, th17_mean_3*, dip_mean_3*, dip_avg_stars/3]


def load_f32_bin(path: str, shape: Tuple[int, ...]) -> np.ndarray:
    arr = np.fromfile(path, dtype="<f4")
    expected = int(np.prod(shape))
    if arr.size != expected:
        raise ValueError(f"{path}: expected {expected} f32 values for {shape}, got {arr.size}")
    return arr.reshape(shape)


def d4_transform_spatial(x: torch.Tensor, k_rot: int, flip_x: bool) -> torch.Tensor:
    """Exact D4 dihedral transform on `(B, C, 44, 44)` (spatial dims = (2, 3), x=col, y=row).
    Order matches `d4_angle_vec`: optional horizontal flip (`flip(dims=(3,))`),
    then `k_rot` counter-clockwise 90-degree rotations (`rot90(k_rot, dims=(2, 3))`).
    """
    if flip_x:
        x = torch.flip(x, dims=(3,))
    if k_rot > 0:
        x = torch.rot90(x, k_rot, dims=(2, 3))
    return x


def d4_transform_angle_vec(cos_sin: torch.Tensor, k_rot: int, flip_x: bool) -> torch.Tensor:
    """Exact matching D4 transform on 2D direction vectors `(B, A, 2)` = `(vx, vy)`
    in image coordinates (`+x = right/col`, `+y = down/row`).
    - Horizontal flip (`x -> W-1-x`): `(vx, vy) -> (-vx, vy)`.
    - `torch.rot90(k=1, dims=(2, 3))` maps `(row=y, col=x) -> (row'=W-1-x, col'=y)`,
      i.e. `(vx, vy) -> (vy, -vx)` per 90-deg CCW step in screen coordinates!
    """
    vx = cos_sin[..., 0]
    vy = cos_sin[..., 1]
    if flip_x:
        vx = -vx
    for _ in range(k_rot & 3):
        vx, vy = vy, -vx
    return torch.stack([vx, vy], dim=-1)


class SEBlock(nn.Module):
    def __init__(self, ch: int, reduction: int = 4) -> None:
        super().__init__()
        mid = max(ch // reduction, 16)
        self.fc1 = nn.Linear(ch, mid)
        self.fc2 = nn.Linear(mid, ch)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        w = x.mean(dim=(2, 3))
        w = torch.sigmoid(self.fc2(F.silu(self.fc1(w)))).unsqueeze(-1).unsqueeze(-1)
        return x * w


class SEResBlock(nn.Module):
    def __init__(self, in_ch: int, out_ch: int, stride: int = 1) -> None:
        super().__init__()
        g = min(8, out_ch)
        self.conv1 = nn.Conv2d(in_ch, out_ch, 3, stride=stride, padding=1, bias=False)
        self.gn1 = nn.GroupNorm(g, out_ch)
        self.conv2 = nn.Conv2d(out_ch, out_ch, 3, stride=1, padding=1, bias=False)
        self.gn2 = nn.GroupNorm(g, out_ch)
        self.se = SEBlock(out_ch)
        self.skip = (
            nn.Sequential(
                nn.Conv2d(in_ch, out_ch, 1, stride=stride, bias=False),
                nn.GroupNorm(g, out_ch),
            )
            if stride != 1 or in_ch != out_ch
            else nn.Identity()
        )

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        h = F.silu(self.gn1(self.conv1(x)))
        h = self.se(self.gn2(self.conv2(h)))
        return F.silu(h + self.skip(x))


class Th17DefenseCriticNet(nn.Module):
    """Multi-Army Critic + 4x44x44 Spatial Failure-Heatmap UNet on RTX 4090."""

    def __init__(
        self,
        num_armies: int,
        in_channels: int = FULL_CHANNELS,
        scalar_dim: int = SCALAR_DIM,
        width: int = 48,
        dropout: float = 0.20,
    ) -> None:
        super().__init__()
        self.num_armies = num_armies
        self.linear_skip = nn.Linear(scalar_dim, SUMMARY_DIM)
        self.army_skip = nn.Linear(scalar_dim, num_armies)

        self.stem = nn.Sequential(
            nn.Conv2d(in_channels, width, 3, stride=1, padding=1, bias=False),
            nn.GroupNorm(8, width),
            nn.SiLU(inplace=True),
        )
        # Encoder: 44 -> 22 -> 11 -> 6
        self.enc1 = SEResBlock(width, width, stride=1)          # 44x44
        self.enc2 = SEResBlock(width, width * 2, stride=2)      # 22x22
        self.enc3 = SEResBlock(width * 2, width * 3, stride=2)  # 11x11
        self.enc4 = SEResBlock(width * 3, width * 4, stride=2)  # 6x6

        self.scalar_net = nn.Sequential(
            nn.Linear(scalar_dim, 96),
            nn.LayerNorm(96),
            nn.SiLU(inplace=True),
            nn.Dropout(0.10),
            nn.Linear(96, 96),
            nn.LayerNorm(96),
            nn.SiLU(inplace=True),
        )
        self.film3 = nn.Linear(96, width * 3 * 2)
        self.film4 = nn.Linear(96, width * 4 * 2)

        # UNet Spatial Heatmap Decoder: 6 -> 11 -> 22 -> 44
        self.dec3 = SEResBlock(width * 4 + width * 3, width * 2)
        self.dec2 = SEResBlock(width * 2 + width * 2, width)
        self.dec1 = SEResBlock(width + width, width)
        self.heat_head = nn.Conv2d(width, HEATMAP_CHANNELS, 1)

        # Global + strictly D4-invariant concentric radial ring fusion (inner core vs outer ring of 6x6)
        fused_dim = width * 4 * 4 + 96
        self.head = nn.Sequential(
            nn.Linear(fused_dim, 128),
            nn.LayerNorm(128),
            nn.SiLU(inplace=True),
            nn.Dropout(dropout),
            nn.Linear(128, 64),
            nn.SiLU(inplace=True),
        )
        self.summary_head = nn.Linear(64, SUMMARY_DIM)
        self.army_head = nn.Linear(64, num_armies)

        # Precompute strictly D4-symmetric radial masks for 6x6 bottleneck feature map
        yy, xx = torch.meshgrid(torch.arange(6), torch.arange(6), indexing="ij")
        rr = torch.hypot(xx.float() - 2.5, yy.float() - 2.5)
        inner_mask = (rr <= 1.8).float()
        outer_mask = (rr > 1.8).float()
        self.register_buffer("inner_w", (inner_mask / inner_mask.sum()).view(1, 1, 6, 6))
        self.register_buffer("outer_w", (outer_mask / outer_mask.sum()).view(1, 1, 6, 6))

        # Small residual init for smooth startup from calibrated scalar skip
        nn.init.zeros_(self.summary_head.bias)
        nn.init.normal_(self.summary_head.weight, std=0.02)
        nn.init.zeros_(self.army_head.bias)
        nn.init.normal_(self.army_head.weight, std=0.02)

    @staticmethod
    def _film(h: torch.Tensor, gb: torch.Tensor) -> torch.Tensor:
        g, b = gb.chunk(2, dim=1)
        g = (1.0 + 0.25 * torch.tanh(g)).unsqueeze(-1).unsqueeze(-1)
        b = (0.25 * torch.tanh(b)).unsqueeze(-1).unsqueeze(-1)
        return h * g + b

    def forward(
        self, x: torch.Tensor, s: torch.Tensor
    ) -> Tuple[torch.Tensor, torch.Tensor, torch.Tensor]:
        se = self.scalar_net(s)
        e1 = self.enc1(self.stem(x))                       # (B, W, 44, 44)
        e2 = self.enc2(e1)                                 # (B, 2W, 22, 22)
        e3 = self._film(self.enc3(e2), self.film3(se))     # (B, 3W, 11, 11)
        e4 = self._film(self.enc4(e3), self.film4(se))     # (B, 4W, 6, 6)

        # Spatial failure & traffic heatmap decoder
        u3 = F.interpolate(e4, size=e3.shape[-2:], mode="bilinear", align_corners=False)
        d3 = self.dec3(torch.cat([u3, e3], dim=1))
        u2 = F.interpolate(d3, size=e2.shape[-2:], mode="bilinear", align_corners=False)
        d2 = self.dec2(torch.cat([u2, e2], dim=1))
        u1 = F.interpolate(d2, size=e1.shape[-2:], mode="bilinear", align_corners=False)
        d1 = self.dec1(torch.cat([u1, e1], dim=1))
        pred_heat = torch.sigmoid(self.heat_head(d1))      # (B, 4, 44, 44) in [0, 1]

        # Strictly D4-invariant global + concentric radial ring pooled heads
        inner_pool = (e4 * self.inner_w).sum(dim=(2, 3))
        outer_pool = (e4 * self.outer_w).sum(dim=(2, 3))
        pooled = torch.cat(
            [
                e4.mean(dim=(2, 3)),
                e4.amax(dim=(2, 3)),
                inner_pool,
                outer_pool,
                se,
            ],
            dim=1,
        )
        feat = self.head(pooled)
        pred_summary = self.linear_skip(s) + self.summary_head(feat)
        pred_army_logits = self.army_skip(s) + self.army_head(feat)
        return pred_summary, pred_army_logits, pred_heat


class VisibleScoutAttackerNet(nn.Module):
    """Strict Visible-Only 24-Hour-Scout Neural Attacker Policy (planes 0 through 31 and 33).

    Zero hidden-trap / Tesla / CC leakage by architecture!
    Predicts for every army k in 0..num_armies:
      - Expected 3-star logits (counter-army selector)
      - Optimal entry angle vector `(cos_theta, sin_theta)`
      - Fixed tempo multiplier (1.0)
    """

    def __init__(self, num_armies: int, width: int = 40) -> None:
        super().__init__()
        self.num_armies = num_armies
        self.stem = nn.Sequential(
            nn.Conv2d(VISIBLE_CHANNELS, width, 3, stride=1, padding=1, bias=False),
            nn.GroupNorm(8, width),
            nn.SiLU(inplace=True),
        )
        self.s1 = SEResBlock(width, width, stride=1)
        self.s2 = SEResBlock(width, width * 2, stride=2)      # 22x22
        self.s3 = SEResBlock(width * 2, width * 3, stride=2)  # 11x11
        self.s4 = SEResBlock(width * 3, width * 4, stride=2)  # 6x6

        # Keep spatial awareness via 2x2 quadrant pooling (critical for directional angle!)
        dim = width * 4 * 4 + width * 4
        self.mlp = nn.Sequential(
            nn.Linear(dim, 192),
            nn.LayerNorm(192),
            nn.SiLU(inplace=True),
            nn.Dropout(0.15),
            nn.Linear(192, 128),
            nn.SiLU(inplace=True),
        )
        self.p3_head = nn.Linear(128, num_armies)
        self.angle_head = nn.Linear(128, num_armies * 2)

    def forward(
        self, x_vis: torch.Tensor
    ) -> Tuple[torch.Tensor, torch.Tensor, torch.Tensor]:
        assert x_vis.shape[1] == VISIBLE_CHANNELS, "AttackerNet MUST receive visible channels only!"
        h = self.s4(self.s3(self.s2(self.s1(self.stem(x_vis)))))
        pooled = torch.cat(
            [
                F.adaptive_avg_pool2d(h, 2).flatten(1),
                h.mean(dim=(2, 3)),
            ],
            dim=1,
        )
        feat = self.mlp(pooled)
        p3_logits = self.p3_head(feat)
        raw_vec = self.angle_head(feat).view(-1, self.num_armies, 2)
        unit_vec = F.normalize(raw_vec, dim=-1, eps=1e-6)
        # The replay includes angle labels but no timing labels. Keep the
        # compiled schedule intact instead of injecting random head weights.
        tempo = torch.ones_like(p3_logits)
        return p3_logits, unit_vec, tempo


def _rankdata(a: np.ndarray) -> np.ndarray:
    # Give tied observations the same midrank.
    _, index, counts = np.unique(a, return_inverse=True, return_counts=True)
    return (np.cumsum(counts) - (counts + 1) / 2)[index]


def spearman_rho(y_true: np.ndarray, y_pred: np.ndarray) -> float:
    if len(y_true) < 3:
        return 0.0
    if float(np.std(y_true)) < 1e-9 or float(np.std(y_pred)) < 1e-9:
        return 0.0
    rt = _rankdata(y_true)
    rp = _rankdata(y_pred)
    rt -= rt.mean()
    rp -= rp.mean()
    denom = float(np.sqrt((rt * rt).sum() * (rp * rp).sum()))
    return float((rt * rp).sum() / denom) if denom > 1e-12 else 0.0


def pairwise_rank_loss(pred: torch.Tensor, target: torch.Tensor) -> torch.Tensor:
    diff_y = target.unsqueeze(1) - target.unsqueeze(0)
    mask = diff_y > 0.05
    if not bool(mask.any()):
        return pred.new_tensor(0.0)
    diff_p = pred.unsqueeze(1) - pred.unsqueeze(0)
    err = F.relu(0.5 * diff_y[mask] - diff_p[mask])
    return (err * err).mean()


@dataclass
class CriticMetrics:
    oof_spearman: float
    oof_score_mae: float
    oof_army_mae: float
    oof_heat_mse: float
    n_samples: int
    n_folds: int


class CriticEnsemble:
    """K-Fold RTX 4090 Multi-Army Critic + Failure-Heatmap Ensemble with fold mean and spread."""

    def __init__(self, num_armies: int, n_folds: int = 4, device: torch.device | None = None) -> None:
        self.num_armies = num_armies
        self.n_folds = n_folds
        self.device = device or torch.device("cuda" if torch.cuda.is_available() else "cpu")
        self.models: list[Th17DefenseCriticNet] = []
        self.normalizers: list[tuple[np.ndarray, ...]] = []

    def fit(
        self,
        x_np: np.ndarray,
        s_np: np.ndarray,
        y_sum_np: np.ndarray,
        y_army_np: np.ndarray,
        y_heat_np: np.ndarray,
        epochs: int = 55,
        batch_size: int = 32,
        lr: float = 1.5e-3,
        seed: int = 2026,
        score_scale: float = 400.0,
    ) -> CriticMetrics:
        n = len(x_np)
        # Hold out entire wall plans, including reflections and rotations.
        groups = {}
        for i, walls in enumerate(x_np[:, 0] > 0):
            key = min(np.packbits(np.rot90(face, k)).tobytes()
                      for face in (walls, walls.T) for k in range(4))
            groups.setdefault(key, []).append(i)
        k = min(len(groups), self.n_folds, max(2, n // 6))
        if k < 2:
            raise ValueError("Validation needs at least two distinct wall plans")
        rng = np.random.default_rng(seed)
        batches = list(groups.values())
        rng.shuffle(batches)
        folds = [[] for _ in range(k)]
        for group in sorted(batches, key=len, reverse=True):
            min(folds, key=len).extend(group)
        self.normalizers = []

        oof_sum = np.zeros_like(y_sum_np)
        oof_army = np.zeros_like(y_army_np)
        oof_heat_mse_acc = 0.0
        oof_count = 0

        self.models = []
        widths = [24, 16, 24, 32, 24]
        use_amp = self.device.type == "cuda"

        for fold in range(k):
            val_idx = np.array(folds[fold])
            tr_idx = np.setdiff1d(np.arange(n), val_idx)
            s_mean = s_np[tr_idx].mean(axis=0)
            s_std = np.maximum(s_np[tr_idx].std(axis=0), 1e-4)
            y_mean = y_sum_np[tr_idx].mean(axis=0)
            y_std = np.maximum(y_sum_np[tr_idx].std(axis=0), 1e-3)
            self.normalizers.append((s_mean, s_std, y_mean, y_std))
            s_norm = (s_np - s_mean) / s_std
            y_norm = (y_sum_np - y_mean) / y_std

            torch.manual_seed(seed + fold * 101)
            model = Th17DefenseCriticNet(
                num_armies=self.num_armies,
                width=widths[fold % len(widths)],
                dropout=0.25,
            ).to(self.device)
            opt = torch.optim.AdamW(model.parameters(), lr=lr, weight_decay=5e-2)
            sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=epochs, eta_min=lr * 0.05)

            x_tr = torch.from_numpy(x_np[tr_idx]).to(self.device)
            s_tr = torch.from_numpy(s_norm[tr_idx]).to(self.device)
            ys_tr = torch.from_numpy(y_norm[tr_idx]).to(self.device)
            ya_tr = torch.from_numpy(y_army_np[tr_idx]).to(self.device)
            yh_tr = torch.from_numpy(y_heat_np[tr_idx]).to(self.device)

            x_va = torch.from_numpy(x_np[val_idx]).to(self.device)
            s_va = torch.from_numpy(s_norm[val_idx]).to(self.device)
            ys_va = torch.from_numpy(y_norm[val_idx]).to(self.device)
            ya_va = torch.from_numpy(y_army_np[val_idx]).to(self.device)
            yh_va = torch.from_numpy(y_heat_np[val_idx]).to(self.device)

            best_val_loss = float("inf")
            best_state = None
            nt = len(tr_idx)
            for ep in range(epochs):
                model.train()
                order = torch.randperm(nt, device=self.device)
                for start in range(0, nt, batch_size):
                    idx = order[start : start + batch_size]
                    xb = x_tr[idx]
                    sb = s_tr[idx]
                    ysb = ys_tr[idx]
                    yab = ya_tr[idx]
                    yhb = yh_tr[idx]

                    # Exact synchronized D4 dihedral augmentation on BOTH input tensor & target heatmaps!
                    k_rot = int(torch.randint(0, 4, (1,)).item())
                    flip_x = bool(torch.randint(0, 2, (1,)).item())
                    xb = d4_transform_spatial(xb, k_rot, flip_x)
                    yhb = d4_transform_spatial(yhb, k_rot, flip_x)

                    opt.zero_grad(set_to_none=True)
                    with torch.autocast(device_type=self.device.type, dtype=torch.bfloat16, enabled=use_amp):
                        ps, pa_logits, ph = model(xb, sb)
                        loss_sum = F.smooth_l1_loss(ps, ysb)
                        loss_rank = pairwise_rank_loss(ps[:, 0], ysb[:, 0]) + 0.5 * pairwise_rank_loss(
                            -ps[:, 3], -ysb[:, 3]
                        )
                        loss_army = F.binary_cross_entropy_with_logits(pa_logits, yab)
                        loss_heat = F.mse_loss(ph, yhb)
                        loss = loss_sum + 0.45 * loss_rank + 0.70 * loss_army + 1.25 * loss_heat
                    loss.backward()
                    torch.nn.utils.clip_grad_norm_(model.parameters(), 2.0)
                    opt.step()
                sched.step()

                # Validation early-stopping checkpoint every 3 epochs (prevents small-n memorization!)
                if (ep + 1) % 3 == 0 or ep + 1 == epochs:
                    model.eval()
                    with torch.no_grad():
                        with torch.autocast(device_type=self.device.type, dtype=torch.bfloat16, enabled=use_amp):
                            ps_v, pa_v, ph_v = model(x_va, s_va)
                            v_loss = float(
                                (
                                    F.smooth_l1_loss(ps_v, ys_va)
                                    + 0.70 * F.binary_cross_entropy_with_logits(pa_v, ya_va)
                                    + 1.00 * F.mse_loss(ph_v, yh_va)
                                ).item()
                            )
                    if v_loss < best_val_loss:
                        best_val_loss = v_loss
                        best_state = {k_n: v_t.detach().cpu().clone() for k_n, v_t in model.state_dict().items()}

            if best_state is not None:
                model.load_state_dict({k_n: v_t.to(self.device) for k_n, v_t in best_state.items()})

            model.eval()
            with torch.no_grad():
                acc_s = torch.zeros((len(val_idx), SUMMARY_DIM), device=self.device)
                acc_a = torch.zeros((len(val_idx), self.num_armies), device=self.device)
                for k_rot in range(4):
                    xr = d4_transform_spatial(x_va, k_rot, False)
                    with torch.autocast(device_type=self.device.type, dtype=torch.bfloat16, enabled=use_amp):
                        ps_v, pa_v, ph_v = model(xr, s_va)
                    acc_s += ps_v.float() * 0.25
                    acc_a += torch.sigmoid(pa_v.float()) * 0.25
                    if k_rot == 0:
                        oof_heat_mse_acc += float(F.mse_loss(ph_v.float(), yh_va).item()) * len(val_idx)
                ps_denorm = acc_s.cpu().numpy() * y_std + y_mean
                pa_prob = acc_a.cpu().numpy()
                oof_sum[val_idx] = ps_denorm
                oof_army[val_idx] = pa_prob
                oof_count += len(val_idx)

            self.models.append(model)

        rho = spearman_rho(y_sum_np[:, 0], oof_sum[:, 0])
        score_mae = float(np.mean(np.abs(y_sum_np[:, 0] - oof_sum[:, 0])) * score_scale)
        army_mae = float(np.mean(np.abs(y_army_np - oof_army)))
        heat_mse = oof_heat_mse_acc / max(oof_count, 1)
        return CriticMetrics(
            oof_spearman=rho,
            oof_score_mae=score_mae,
            oof_army_mae=army_mae,
            oof_heat_mse=heat_mse,
            n_samples=n,
            n_folds=k,
        )

    @torch.no_grad()
    def predict(
        self, x_np: np.ndarray, s_np: np.ndarray, batch_size: int = 128
    ) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Return `(mean_summary, std_composite, mean_army_p3)` with 4x rotation TTA."""
        assert self.models and len(self.models) == len(self.normalizers)
        n = len(x_np)
        use_amp = self.device.type == "cuda"

        fold_sum = np.zeros((len(self.models), n, SUMMARY_DIM), dtype=np.float32)
        fold_army = np.zeros((len(self.models), n, self.num_armies), dtype=np.float32)

        for mi, model in enumerate(self.models):
            s_mean, s_std, y_mean, y_std = self.normalizers[mi]
            s_norm = (s_np - s_mean) / s_std
            model.eval()
            for start in range(0, n, batch_size):
                end = min(n, start + batch_size)
                xb = torch.from_numpy(x_np[start:end]).to(self.device)
                sb = torch.from_numpy(s_norm[start:end]).to(self.device)
                acc_s = torch.zeros((end - start, SUMMARY_DIM), device=self.device)
                acc_a = torch.zeros((end - start, self.num_armies), device=self.device)
                for k_rot in range(4):
                    xr = d4_transform_spatial(xb, k_rot, False)
                    with torch.autocast(device_type=self.device.type, dtype=torch.bfloat16, enabled=use_amp):
                        ps, pa, _ = model(xr, sb)
                    acc_s += ps.float() * 0.25
                    acc_a += torch.sigmoid(pa.float()) * 0.25
                fold_sum[mi, start:end] = acc_s.cpu().numpy() * y_std + y_mean
                fold_army[mi, start:end] = acc_a.cpu().numpy()

        mean_sum = fold_sum.mean(axis=0)
        std_comp = fold_sum[:, :, 0].std(axis=0)
        mean_army = fold_army.mean(axis=0)
        return mean_sum, std_comp, mean_army


def train_visible_attacker(
    x_full_np: np.ndarray,
    y_army_p3_np: np.ndarray,
    y_army_angles_np: np.ndarray,
    device: torch.device,
    epochs: int = 50,
    batch_size: int = 32,
    lr: float = 1.5e-3,
    seed: int = 2026,
) -> Tuple[VisibleScoutAttackerNet, float]:
    """Train the strict Visible-Only 24h-Scout Neural Attacker Policy on RTX 4090.
    Uses the same visible planes as policy training.
    Advantage-weights 3-star breakthrough angles 3x higher than failed attacks!
    """
    torch.manual_seed(seed)
    num_armies = y_army_p3_np.shape[1]
    model = VisibleScoutAttackerNet(num_armies=num_armies).to(device)
    opt = torch.optim.AdamW(model.parameters(), lr=lr, weight_decay=1e-2)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=epochs, eta_min=lr * 0.05)

    x_vis = torch.from_numpy(scout_input(x_full_np)).to(device)
    y_p3 = torch.from_numpy(y_army_p3_np).to(device)
    cos_sin = np.stack([np.cos(y_army_angles_np), np.sin(y_army_angles_np)], axis=-1).astype(np.float32)
    y_vec = torch.from_numpy(cos_sin).to(device)
    # Advantage weight: emphasize high-performing breakthrough angles (3-star = 3.0, hold = 0.7)
    adv_w = (0.7 + 2.3 * y_p3).detach()

    n = len(x_vis)
    use_amp = device.type == "cuda"
    model.train()
    last_loss = 0.0
    for _ in range(epochs):
        order = torch.randperm(n, device=device)
        for start in range(0, n, batch_size):
            idx = order[start : start + batch_size]
            xb = x_vis[idx]
            pb = y_p3[idx]
            vb = y_vec[idx]
            wb = adv_w[idx]

            k_rot = int(torch.randint(0, 4, (1,)).item())
            flip_x = bool(torch.randint(0, 2, (1,)).item())
            xb = d4_transform_spatial(xb, k_rot, flip_x)
            vb = d4_transform_angle_vec(vb, k_rot, flip_x)

            opt.zero_grad(set_to_none=True)
            with torch.autocast(device_type=device.type, dtype=torch.bfloat16, enabled=use_amp):
                pred_p3, pred_vec, _ = model(xb)
                loss_p3 = F.binary_cross_entropy_with_logits(pred_p3, pb)
                cos_sim = (pred_vec * vb).sum(dim=-1)
                loss_ang = ((1.0 - cos_sim) * wb).mean()
                loss = loss_p3 + 1.2 * loss_ang
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 2.0)
            opt.step()
            last_loss = float(loss.item())
        sched.step()
    model.eval()
    return model, last_loss


@torch.no_grad()
def propose_neural_attacks(
    attacker: VisibleScoutAttackerNet,
    x_full_np: np.ndarray,
    army_ids: list[str],
    device: torch.device,
) -> list[list[dict]]:
    """Run strict visible-only inference to propose `(army_id, entry_angle_rad, tempo_scale)`
    hints for the Rust 24h-Scout Red-Team evaluator."""
    x_vis = torch.from_numpy(scout_input(x_full_np)).to(device)
    attacker.eval()
    use_amp = device.type == "cuda"
    with torch.autocast(device_type=device.type, dtype=torch.bfloat16, enabled=use_amp):
        _, unit_vec, tempo = attacker(x_vis)
    vec_np = unit_vec.float().cpu().numpy()
    tempo_np = tempo.float().cpu().numpy()
    out: list[list[dict]] = []
    for i in range(len(x_vis)):
        hints = []
        for ai, aid in enumerate(army_ids):
            ang = float(math.atan2(float(vec_np[i, ai, 1]), float(vec_np[i, ai, 0])))
            hints.append(
                {
                    "army_id": aid,
                    "entry_angle_rad": ang,
                    "tempo_scale": float(tempo_np[i, ai]),
                }
            )
        out.append(hints)
    return out

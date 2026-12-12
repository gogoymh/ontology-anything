# Calibrated Uncertainty for Crop Yield Forecasts from Satellite Time Series

## Authors

| Author | Affiliation |
|---|---|
| Elena Marchetti | Verdana Agricultural University |
| Tomas Ibarra | Verdana Agricultural University |
| Grace Whitfield | Orbis Earth Analytics |

## Abstract

Yield forecasts guide insurance pricing and food-security planning, yet most models report a single number without a usable error band. We introduce YieldQuant, a quantile regression head for multispectral time series. YieldQuant builds on the TempoSat encoder, which was proposed in "TempoSat: Self-Supervised Encoders for Satellite Time Series", and keeps its weights frozen.

We evaluate on AgriSat-US and CropWatch-EU. AgriSat-US was released by Orbis Earth Analytics; CropWatch-EU was compiled by the European Crop Monitoring Office.

## Results (CRPS, lower is better)

| Method | AgriSat-US | CropWatch-EU |
|---|---|---|
| TempoSat + linear head | 0.142 | 0.188 |
| YieldQuant | 0.117 | 0.161 |

YieldQuant outperforms TempoSat on both datasets, and its 90% intervals cover 89.4% of the held-out county yields.

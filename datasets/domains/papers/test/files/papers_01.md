# TideNet: Lightweight Segmentation of Plankton Imagery

Authors: Mireille Okonjo (Halden Institute of Marine Science), Keiko Amari (Northgate University)

## Abstract

We present TideNet, a lightweight segmentation network for in-situ plankton images. TideNet builds on U-Lattice and replaces its encoder with depthwise separable blocks, which cuts memory use enough to run on a buoy-mounted camera. We report experiments on PlanktonSet-2 and CoralScan. On PlanktonSet-2, TideNet outperforms AtrousFormer by 3.1 mIoU while using one fifth of the parameters. It also beats U-Lattice on CoralScan by 2.4 mIoU.

## Related work

Encoder-decoder networks remain the default for marine imagery because labelled data is scarce and objects are small. U-Lattice was introduced in "U-Lattice: Dense Skip Paths for Image Segmentation" and is still the most common baseline in the field. PlanktonSet-2 was released by the Halden Institute of Marine Science in 2024; CoralScan was collected by Reefwatch Labs from reef surveys in shallow water. Both datasets contain hand-drawn masks for every organism larger than 20 pixels.

## Data availability

Code and trained weights are released under the Apache-2.0 license. Correspondence: Mireille Okonjo.

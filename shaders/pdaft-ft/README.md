# `pdaft-ft` Shader Pack

Standalone MIT-licensed WGSL shader pack inspired by arcade-stage PBR/NPR character rendering.

## Features
- Split `MaterialClass` shading (`Skin`, anisotropic `Hair`, `Cloth`, `Tights`, glossy `Eye`, `Metal`)
- 4-tap PCF directional shadow mapping + hemisphere IBL
- ACES filmic tone mapping with controller morph exposure/rim/shadow support

## Usage
```bash
mmn shader check shaders/pdaft-ft
mmn snapshot --model model.pmx --out out.png --shader pdaft-ft
mikumikunext --model model.pmx --shader pdaft-ft
```

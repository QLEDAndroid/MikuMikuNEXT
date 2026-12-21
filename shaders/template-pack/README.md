# `template-pack` Shader Pack

Copy this directory (`shaders/template-pack/`) to build your own open-source WGSL shader pack for MikuMikuNEXT.

See [docs/SHADER_PACK_SPEC.md](../../docs/SHADER_PACK_SPEC.md) for the full binding contract and validation workflow.

## Quick Start
```bash
mmn shader check shaders/my-pack
mmn snapshot --model model.pmx --out preview.png --shader shaders/my-pack
```

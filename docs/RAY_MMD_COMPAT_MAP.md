# Ray-MMD Reforge -> Native WGSL Compatibility Map

Reference source bundled in `vendor/ray-mmd-reforge/`.

## 1. Global Config Files (`ray.conf`, `ray_advanced.conf`)
| Ray-MMD Macro / Setting | Native `RaycastConfig` Field (`mmn-render`) |
| --- | --- |
| `SHADOW_QUALITY` | `ShadowConfig::cascade_resolution` (`512` / `1024` / `2048` / `4096`) |
| `SSAO_QUALITY` | `SsaoConfig::quality` (`Off`, `Low`, `Medium`, `High`) |
| `SSR_QUALITY` | `SsrConfig::enabled` + `max_steps` |
| `BLOOM_QUALITY` | `BloomConfig::intensity` + `threshold` |
| `TONEMAPPING_OPERATOR` | `ToneMapMode` (`Linear`, `Reinhard`, `Filmic`, `Aces`, `RayMmdLegacy`) |
| `FOG_ENABLE` | `VolumetricFogConfig::enabled` |

## 2. Controller `.pmx` Morphs -> Uniform Buffers
| Legacy Controller File | Morph Names (JP/EN) | Native WGSL Uniform |
| --- | --- | --- |
| `LightingController.pmx` | `SunLight+`/`-`, `IBL+`/`-`, `BloomThreshold`, `Exposure`, `Contrast`, `Saturation`, `Gamma` | `GlobalLightingUniforms` + `PostProcessUniforms` |
| `FogController.pmx` | `FogDensity`, `FogRange`, `FogR/G/B`, `FogHeight` | `VolumetricFogUniforms` |
| `SkyVisibilityController.pmx` | `EnvRotateX/Y/Z`, `EnvDiffLight`, `EnvSpecLight` | `SkyboxUniforms` |
| `Lighting/DirectionalLight.pmx`, `PointLight.pmx`, `DiskLight.pmx`, `LED.pmx` | Position/Rotation bone + `R/G/B`, `Intensity`, `Range` morphs | `DynamicLightBuffer[]` |

## 3. Material `.fx` Parameter Importer (`Materials/*.fx`)
Instead of executing DX9 HLSL `.fx` files at runtime, `mmn-render::ray_compat` parses the `#define` header block of Ray-MMD material `.fx` files:
- `ALBEDO_MAP_FROM` / `ALBEDO_MAP_FILE` / `albedo` -> `PbrMaterial::base_color` + texture slot
- `SMOOTHNESS_MAP_FROM` / `smoothness` -> `PbrMaterial::roughness = 1.0 - smoothness`
- `METALNESS_MAP_FROM` / `metalness` -> `PbrMaterial::metallic`
- `NORMAL_MAP_FROM` / `NORMAL_MAP_FILE` / `normalScale` -> `PbrMaterial::normal_map` + scale
- `CUSTOM_ENABLE` (`Skin`, `Cloth`, `ClearCoat`, `Toon`, `Emissive`) -> `MaterialShadingModel` enum

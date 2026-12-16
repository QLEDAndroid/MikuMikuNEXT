//! DirectX `.x` text-format mesh types.

/// A parsed text-format `.x` file (frames plus any top-level meshes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XModel {
    pub frames: Vec<XFrame>,
    pub meshes: Vec<XMesh>,
}

/// A frame node in the `.x` hierarchy.
#[derive(Debug, Clone, PartialEq)]
pub struct XFrame {
    pub name: String,
    pub transform: [[f32; 4]; 4],
    pub meshes: Vec<XMesh>,
    pub children: Vec<XFrame>,
}

impl Default for XFrame {
    fn default() -> Self {
        Self {
            name: String::new(),
            transform: IDENTITY,
            meshes: Vec::new(),
            children: Vec::new(),
        }
    }
}

/// Row-major 4x4 identity matrix used when a frame omits `FrameTransformMatrix`.
pub const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// A mesh with triangulated faces and optional normals, UVs, materials, skin.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XMesh {
    pub name: String,
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub face_normals: Vec<[u32; 3]>,
    pub texture_coords: Vec<[f32; 2]>,
    pub materials: Vec<XMaterial>,
    pub face_materials: Vec<u32>,
    pub skin: Option<XSkin>,
}

/// Material settings carried by `MeshMaterialList`.
#[derive(Debug, Clone, PartialEq)]
pub struct XMaterial {
    pub diffuse: [f32; 4],
    pub power: f32,
    pub specular: [f32; 3],
    pub emissive: [f32; 3],
    pub texture: Option<String>,
}

impl Default for XMaterial {
    fn default() -> Self {
        Self {
            diffuse: [1.0, 1.0, 1.0, 1.0],
            power: 1.0,
            specular: [0.0, 0.0, 0.0],
            emissive: [0.0, 0.0, 0.0],
            texture: None,
        }
    }
}

/// `XSkinMeshHeader` limits, kept for validation/inspection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XSkinHeader {
    pub max_weights_per_vertex: u32,
    pub max_weights_per_face: u32,
    pub bone_count: u32,
}

/// Per-bone vertex weights from a `SkinWeights` block.
#[derive(Debug, Clone, PartialEq)]
pub struct XSkinWeights {
    pub bone_name: String,
    pub weights: Vec<(u32, f32)>,
}

/// Combined skinning data for one mesh.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XSkin {
    pub header: Option<XSkinHeader>,
    pub weights: Vec<XSkinWeights>,
}

use std::path::{Path, PathBuf};

use glam::{Mat3, Mat4, Vec3};
use gltf::image::Source as ImageSource;

use crate::assets::texture::{TextureData, load_texture_bytes};
use crate::core::read_asset_bytes;
use crate::physics::Aabb;
use crate::renderer::buffers::{MeshData, Vertex, compute_aabb, compute_flat_normals};

/// Optional PBR texture maps of a material.
#[derive(Clone, Debug, Default)]
pub struct MaterialMaps {
    pub base_color: Option<TextureData>,
    pub normal: Option<TextureData>,
    pub metallic_roughness: Option<TextureData>,
    pub emissive: Option<TextureData>,
    pub occlusion: Option<TextureData>,
}

/// Owned material values extracted from a glTF material.
#[derive(Clone, Debug)]
pub struct LoadedMaterial {
    /// Public asset metadata kept for tools and future material browsers.
    #[allow(dead_code)]
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub unlit: bool,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_cutoff: Option<f32>,
    pub blend: bool,
    pub mask: bool,
    pub double_sided: bool,
    pub maps: MaterialMaps,
}

impl Default for LoadedMaterial {
    fn default() -> Self {
        Self {
            name: String::new(),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.0, 0.0, 0.0],
            unlit: false,
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_cutoff: None,
            blend: false,
            mask: false,
            double_sided: false,
            maps: MaterialMaps::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedMesh {
    pub name: String,
    pub mesh: MeshData,
    pub material: LoadedMaterial,
}

#[derive(Clone, Debug)]
pub struct LoadedAsset {
    /// Public asset metadata kept for tools and future asset browsers.
    #[allow(dead_code)]
    pub name: String,
    pub meshes: Vec<LoadedMesh>,
    pub bounds: Aabb,
}

/// Normalize a model path into a stable asset key such as `models/foo.glb`.
pub fn normalize_model_key(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    let assets_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        if let Ok(stripped) = candidate.strip_prefix(&assets_root) {
            return stripped.to_string_lossy().replace('\\', "/");
        }
        if let Some(index) = trimmed.rfind("/assets/") {
            return trimmed[index + "/assets/".len()..].to_string();
        }
        return trimmed.to_string();
    }
    trimmed
        .strip_prefix("assets/")
        .unwrap_or(trimmed)
        .to_string()
}

pub fn find_model_file(dir: &str) -> Option<String> {
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("glb") || ext.eq_ignore_ascii_case("gltf"))
                .unwrap_or(false)
        })
        .collect();

    candidates.sort();
    candidates
        .iter()
        .find(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("glb"))
                .unwrap_or(false)
        })
        .or_else(|| candidates.first())
        .map(|path| path.to_string_lossy().into_owned())
}

fn node_world_matrix(node: gltf::Node<'_>, parent: Mat4, mesh_index: usize) -> Option<Mat4> {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent * local;
    if node.mesh().map(|mesh| mesh.index()) == Some(mesh_index) {
        return Some(world);
    }
    for child in node.children() {
        if let Some(found) = node_world_matrix(child, world, mesh_index) {
            return Some(found);
        }
    }
    None
}

fn find_mesh_world_matrix(document: &gltf::Document, mesh_index: usize) -> Mat4 {
    for scene in document.scenes() {
        for node in scene.nodes() {
            if let Some(matrix) = node_world_matrix(node, Mat4::IDENTITY, mesh_index) {
                return matrix;
            }
        }
    }
    for node in document.nodes() {
        if let Some(matrix) = node_world_matrix(node, Mat4::IDENTITY, mesh_index) {
            return matrix;
        }
    }
    Mat4::IDENTITY
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &value[i + 1..i + 3];
            if let Ok(decoded) = u8::from_str_radix(hex, 16) {
                out.push(decoded);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn load_image_source(
    image: &gltf::Image<'_>,
    buffers: &[gltf::buffer::Data],
    base_dir: &Path,
    material_name: &str,
) -> Option<TextureData> {
    let result = match image.source() {
        ImageSource::View { view, .. } => {
            let Some(data) = buffers.get(view.buffer().index()) else {
                return None;
            };
            let start = view.offset();
            let Some(end) = start.checked_add(view.length()) else {
                return None;
            };
            let Some(bytes) = data.0.get(start..end) else {
                return None;
            };
            load_texture_bytes(bytes)
        }
        ImageSource::Uri { uri, .. } => {
            if uri.starts_with("data:") {
                return None;
            }
            let decoded = percent_decode(uri);
            let path = if Path::new(&decoded).is_absolute() {
                PathBuf::from(decoded)
            } else {
                base_dir.join(decoded)
            };
            let path_string = path.to_string_lossy().into_owned();
            match read_asset_bytes(&path_string) {
                Ok(bytes) => load_texture_bytes(&bytes),
                Err(err) => Err(err),
            }
        }
    };
    match result {
        Ok(texture_data) => Some(texture_data),
        Err(err) => {
            eprintln!(
                "Warning: failed to load texture for material {material_name:?}: {err}"
            );
            None
        }
    }
}

fn load_map(
    info: Option<gltf::texture::Info<'_>>,
    buffers: &[gltf::buffer::Data],
    base_dir: &Path,
    material_name: &str,
) -> Option<TextureData> {
    let info = info?;
    let image = info.texture().source();
    load_image_source(&image, buffers, base_dir, material_name)
}

fn material_from_gltf(
    material: &gltf::Material<'_>,
    buffers: &[gltf::buffer::Data],
    base_dir: &Path,
) -> LoadedMaterial {
    let pbr = material.pbr_metallic_roughness();
    let base_color = pbr.base_color_factor();
    let metallic = pbr.metallic_factor().clamp(0.0, 1.0);
    let roughness = pbr.roughness_factor().clamp(0.0, 1.0);
    let emissive_strength = material.emissive_strength().unwrap_or(1.0).max(0.0);
    let emissive_factor = material.emissive_factor();
    let (alpha_cutoff, blend, mask) = match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => (None, false, false),
        gltf::material::AlphaMode::Mask => {
            (Some(material.alpha_cutoff().unwrap_or(0.5)), false, true)
        }
        gltf::material::AlphaMode::Blend => (None, true, false),
    };
    let name = material.name().unwrap_or("material").to_string();
    let base_color_map = load_map(pbr.base_color_texture(), buffers, base_dir, &name);
    let metallic_roughness_map = load_map(pbr.metallic_roughness_texture(), buffers, base_dir, &name);
    let normal_info = material.normal_texture();
    let normal_scale = normal_info
        .as_ref()
        .map(|info| info.scale().max(0.0))
        .unwrap_or(1.0);
    let normal_map = normal_info.and_then(|info| {
        let image = info.texture().source();
        load_image_source(&image, buffers, base_dir, &name)
    });
    let emissive_map = load_map(material.emissive_texture(), buffers, base_dir, &name);
    let occlusion_info = material.occlusion_texture();
    let occlusion_strength = occlusion_info
        .as_ref()
        .map(|info| info.strength().clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let occlusion_map = occlusion_info.and_then(|info| {
        let image = info.texture().source();
        load_image_source(&image, buffers, base_dir, &name)
    });

    LoadedMaterial {
        name,
        base_color,
        metallic,
        roughness,
        emissive: [
            emissive_factor[0] * emissive_strength,
            emissive_factor[1] * emissive_strength,
            emissive_factor[2] * emissive_strength,
        ],
        unlit: material.unlit(),
        normal_scale,
        occlusion_strength,
        alpha_cutoff,
        blend,
        mask,
        double_sided: material.double_sided(),
        maps: MaterialMaps {
            base_color: base_color_map,
            normal: normal_map,
            metallic_roughness: metallic_roughness_map,
            emissive: emissive_map,
            occlusion: occlusion_map,
        },
    }
}

fn primitive_to_mesh(
    primitive: &gltf::Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    world: Mat4,
) -> Option<MeshData> {
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        eprintln!(
            "Warning: skipping non-triangle glTF primitive (mode {:?}).",
            primitive.mode()
        );
        return None;
    }

    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| &data.0[..]));
    let positions: Vec<[f32; 3]> = reader.read_positions()?.collect();
    if positions.is_empty() {
        return None;
    }

    let normal_matrix = Mat3::from_mat4(world).inverse().transpose();
    let normals: Option<Vec<[f32; 3]>> = reader
        .read_normals()
        .map(|iter| iter.collect::<Vec<_>>())
        .filter(|normals| normals.len() == positions.len());
    let texcoords: Option<Vec<[f32; 2]>> = reader
        .read_tex_coords(0)
        .map(|iter| iter.into_f32().collect::<Vec<_>>())
        .filter(|uvs| uvs.len() == positions.len());
    let colors: Option<Vec<[f32; 4]>> = reader
        .read_colors(0)
        .map(|iter| iter.into_rgba_f32().collect::<Vec<_>>())
        .filter(|colors| colors.len() == positions.len());

    let mut vertices = Vec::with_capacity(positions.len());
    for (i, position) in positions.iter().enumerate() {
        let world_pos = world.transform_point3(Vec3::from_array(*position));
        let normal = normals
            .as_ref()
            .and_then(|list| list.get(i))
            .map(|normal| {
                let n = (normal_matrix * Vec3::from_array(*normal)).normalize_or_zero();
                if n.length_squared() > 0.5 {
                    [n.x, n.y, n.z]
                } else {
                    [0.0, 1.0, 0.0]
                }
            })
            .unwrap_or([0.0, 0.0, 0.0]);
        let uv = texcoords
            .as_ref()
            .and_then(|list| list.get(i))
            .copied()
            .unwrap_or([0.0, 0.0]);
        let color = colors
            .as_ref()
            .and_then(|list| list.get(i))
            .map(|c| [c[0], c[1], c[2]])
            .unwrap_or([1.0, 1.0, 1.0]);

        vertices.push(Vertex {
            pos: [world_pos.x, world_pos.y, world_pos.z],
            color,
            normal,
            uv,
        });
    }

    let mut indices: Vec<u32> = match reader.read_indices() {
        Some(iter) => iter.into_u32().collect(),
        None => (0..vertices.len() as u32).collect(),
    };
    let max_index = vertices.len() as u32;
    indices.retain(|index| *index < max_index);
    if indices.len() < 3 {
        return None;
    }
    if indices.len() % 3 != 0 {
        indices.truncate(indices.len() - indices.len() % 3);
    }

    if normals.is_none() {
        compute_flat_normals(&mut vertices, &indices);
    }

    Some(MeshData { vertices, indices })
}

/// Load every mesh primitive from a glTF/GLB file into CPU-side data.
pub fn load_gltf_asset(path: &str) -> Result<LoadedAsset, String> {
    let bytes = read_asset_bytes(path)?;
    let gltf = gltf::Gltf::from_slice(&bytes).map_err(|err| format!("gltf parse failed: {err}"))?;
    let base_dir = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let buffers = gltf::import_buffers(&gltf.document, Some(base_dir), gltf.blob)
        .map_err(|err| format!("gltf buffer import failed: {err}"))?;

    let mut loaded_meshes = Vec::new();
    for mesh in gltf.document.meshes() {
        let world = find_mesh_world_matrix(&gltf.document, mesh.index());
        for (primitive_index, primitive) in mesh.primitives().enumerate() {
            let Some(mesh_data) = primitive_to_mesh(&primitive, &buffers, world) else {
                continue;
            };
            let material = material_from_gltf(&primitive.material(), &buffers, base_dir);
            let name = mesh
                .name()
                .map(|name| format!("{name}_{primitive_index}"))
                .unwrap_or_else(|| format!("mesh_{}_{}", mesh.index(), primitive_index));
            loaded_meshes.push(LoadedMesh {
                name,
                mesh: mesh_data,
                material,
            });
        }
    }

    if loaded_meshes.is_empty() {
        return Err("file contains no triangle primitives".to_string());
    }

    let mut bounds = compute_aabb(&loaded_meshes[0].mesh.vertices);
    for loaded in loaded_meshes.iter().skip(1) {
        bounds = bounds.union(&compute_aabb(&loaded.mesh.vertices));
    }

    let name = Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());

    Ok(LoadedAsset {
        name,
        meshes: loaded_meshes,
        bounds,
    })
}

/// Compatibility helper returning the first loaded mesh.
#[allow(dead_code)] // Public compatibility API reserved for games and tools.
pub fn load_gltf_mesh(path: &str) -> Result<MeshData, String> {
    let asset = load_gltf_asset(path)?;
    asset
        .meshes
        .into_iter()
        .next()
        .map(|loaded| loaded.mesh)
        .ok_or_else(|| "file contains no meshes".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_directory_and_file_do_not_panic() {
        assert!(find_model_file("/tmp/opencode/rage_missing_models_dir").is_none());
        assert!(load_gltf_asset("/tmp/opencode/rage_missing_model.glb").is_err());
        assert!(load_gltf_mesh("/tmp/opencode/rage_missing_model.glb").is_err());
    }
}

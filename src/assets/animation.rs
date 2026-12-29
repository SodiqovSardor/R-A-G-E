//! CPU skeletal animation: skeleton data, glTF-ready animation clips, pose
//! evaluation, crossfade blending, and a procedural articulated test rig.

use glam::{Mat4, Quat, Vec3};

use crate::renderer::buffers::SkinnedVertex;

/// Hard cap on joints per skeleton/skin. Rigs above this are clamped with a
/// warning by the glTF loader.
pub const MAX_JOINTS_PER_SKIN: usize = 128;
/// Largest simulation step accepted by [`Animator::update`].
const MAX_ANIMATION_DT: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointPose {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for JointPose {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl JointPose {
    pub fn local_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            sanitize_vec3(self.scale, Vec3::ONE),
            normalize_quat(self.rotation),
            sanitize_vec3(self.translation, Vec3::ZERO),
        )
    }

    /// Blend two poses: linear translation/scale, shortest-path slerp rotation.
    pub fn blend(a: &JointPose, b: &JointPose, t: f32) -> Self {
        let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
        Self {
            translation: sanitize_vec3(a.translation, Vec3::ZERO)
                .lerp(sanitize_vec3(b.translation, Vec3::ZERO), t),
            rotation: slerp_shortest(a.rotation, b.rotation, t),
            scale: sanitize_vec3(a.scale, Vec3::ONE).lerp(sanitize_vec3(b.scale, Vec3::ONE), t),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub name: String,
    /// Parent joint index inside this skeleton; `None` for a root joint.
    pub parent: Option<usize>,
    pub rest: JointPose,
    pub inverse_bind: Mat4,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub joints: Vec<Joint>,
    pub children: Vec<Vec<usize>>,
}

impl Skeleton {
    /// Build a skeleton and its parent->child lists. Invalid parent indices are
    /// treated as roots so the hierarchy stays safe.
    pub fn new(mut joints: Vec<Joint>) -> Self {
        if joints.len() > MAX_JOINTS_PER_SKIN {
            eprintln!(
                "Warning: skeleton has {} joints; clamping to {}.",
                joints.len(),
                MAX_JOINTS_PER_SKIN
            );
            joints.truncate(MAX_JOINTS_PER_SKIN);
        }
        let mut skeleton = Self {
            joints,
            children: Vec::new(),
        };
        let joint_count = skeleton.joints.len();
        for (index, joint) in skeleton.joints.iter_mut().enumerate() {
            if let Some(parent) = joint.parent {
                if parent >= joint_count || parent == index {
                    joint.parent = None;
                }
            }
        }
        skeleton.rebuild_children();
        skeleton
    }

    pub fn rebuild_children(&mut self) {
        let count = self.joints.len();
        self.children = vec![Vec::new(); count];
        for (index, joint) in self.joints.iter().enumerate() {
            if let Some(parent) = joint.parent {
                if parent < count && parent != index {
                    self.children[parent].push(index);
                }
            }
        }
    }

    pub fn joint_count(&self) -> usize {
        self.joints.len()
    }

    pub fn rest_poses(&self) -> Vec<JointPose> {
        self.joints.iter().map(|joint| joint.rest).collect()
    }

    /// Hierarchical local TRS -> mesh-local global matrices. Missing or
    /// malformed local poses fall back to the joint rest pose.
    pub fn local_to_global(&self, local_poses: &[JointPose]) -> Vec<Mat4> {
        let count = self.joints.len();
        let local: Vec<JointPose> = (0..count)
            .map(|index| {
                local_poses
                    .get(index)
                    .copied()
                    .unwrap_or(self.joints[index].rest)
            })
            .collect();
        let mut out = vec![Mat4::IDENTITY; count];
        let mut state = vec![0u8; count];
        for index in 0..count {
            compute_global(index, &self.joints, &local, &mut out, &mut state);
        }
        out
    }

    /// Final skinning palette: `global_joint * inverse_bind_matrix` in
    /// mesh-local space (the entity model matrix applies once in the shader).
    #[allow(dead_code)] // Public skeleton helper reserved for games and tools.
    pub fn skin_palette(&self, local_poses: &[JointPose]) -> Vec<Mat4> {
        let globals = self.local_to_global(local_poses);
        globals
            .iter()
            .enumerate()
            .map(|(index, global)| {
                let inverse_bind = self
                    .joints
                    .get(index)
                    .map(|joint| joint.inverse_bind)
                    .unwrap_or(Mat4::IDENTITY);
                sanitize_mat4(*global * inverse_bind)
            })
            .collect()
    }

    pub fn parent(&self, index: usize) -> Option<usize> {
        self.joints.get(index).and_then(|joint| joint.parent)
    }

    #[allow(dead_code)] // Public hierarchy helper reserved for games and tools.
    pub fn children_of(&self, index: usize) -> &[usize] {
        self.children.get(index).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Skeleton + clip bundle returned by the glTF loader for skinned meshes.
#[derive(Clone, Debug)]
pub struct SkinnedRigData {
    #[allow(dead_code)] // Public rig metadata reserved for games and tools.
    pub skeleton: Skeleton,
    #[allow(dead_code)] // Public rig metadata reserved for games and tools.
    pub clips: Vec<AnimationClip>,
    /// Conservative mesh-local culling radius covering animated limbs.
    #[allow(dead_code)] // Public rig metadata reserved for games and tools.
    pub skin_radius: f32,
}

fn compute_global(
    index: usize,
    joints: &[Joint],
    local: &[JointPose],
    out: &mut [Mat4],
    state: &mut [u8],
) -> Mat4 {
    if state[index] == 2 {
        return out[index];
    }
    if state[index] == 1 {
        // Cycle guard: break the loop with identity.
        return Mat4::IDENTITY;
    }
    state[index] = 1;
    let local_m = local[index].local_matrix();
    let parent_m = match joints[index].parent {
        Some(parent) if parent < joints.len() && parent != index => {
            compute_global(parent, joints, local, out, state)
        }
        _ => Mat4::IDENTITY,
    };
    let global = sanitize_mat4(parent_m * local_m);
    out[index] = global;
    state[index] = 2;
    global
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Step,
    Linear,
    CubicSpline,
}

fn normalize_quat(quat: Quat) -> Quat {
    if quat.is_finite() && quat.length_squared() > 1e-12 {
        quat.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn raw_quat(values: [f32; 4]) -> Quat {
    Quat::from_xyzw(
        if values[0].is_finite() { values[0] } else { 0.0 },
        if values[1].is_finite() { values[1] } else { 0.0 },
        if values[2].is_finite() { values[2] } else { 0.0 },
        if values[3].is_finite() { values[3] } else { 0.0 },
    )
}

fn sanitize_vec3(value: Vec3, fallback: Vec3) -> Vec3 {
    if value.is_finite() {
        value
    } else {
        fallback
    }
}

fn sanitize_mat4(value: Mat4) -> Mat4 {
    if value.is_finite() {
        value
    } else {
        Mat4::IDENTITY
    }
}

/// Shortest-path spherical interpolation, guarded against zero-length and
/// non-finite quaternions.
pub fn slerp_shortest(a: Quat, b: Quat, t: f32) -> Quat {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let a = normalize_quat(a);
    let mut b = normalize_quat(b);
    if a.dot(b) < 0.0 {
        b = -b;
    }
    normalize_quat(a.slerp(b, t))
}

#[derive(Clone, Debug)]
pub struct Vec3Track {
    pub times: Vec<f32>,
    pub values: Vec<Vec3>,
    /// Cubic in-tangents per keyframe (empty unless `CubicSpline`).
    pub in_tangents: Vec<Vec3>,
    /// Cubic out-tangents per keyframe (empty unless `CubicSpline`).
    pub out_tangents: Vec<Vec3>,
    pub interpolation: Interpolation,
}

impl Vec3Track {
    pub fn new(
        times: Vec<f32>,
        values: Vec<Vec3>,
        in_tangents: Vec<Vec3>,
        out_tangents: Vec<Vec3>,
        interpolation: Interpolation,
    ) -> Option<Self> {
        let count = times.len().min(values.len());
        if count == 0 {
            return None;
        }
        let cubic = interpolation == Interpolation::CubicSpline;
        let mut keys: Vec<(f32, Vec3, Vec3, Vec3)> = Vec::with_capacity(count);
        for index in 0..count {
            let time = times[index];
            if !time.is_finite() {
                continue;
            }
            let value = sanitize_vec3(values[index], Vec3::ZERO);
            let (in_tangent, out_tangent) = if cubic {
                let in_t = in_tangents
                    .get(index)
                    .copied()
                    .map(|v| sanitize_vec3(v, Vec3::ZERO))
                    .unwrap_or(Vec3::ZERO);
                let out_t = out_tangents
                    .get(index)
                    .copied()
                    .map(|v| sanitize_vec3(v, Vec3::ZERO))
                    .unwrap_or(Vec3::ZERO);
                (in_t, out_t)
            } else {
                (Vec3::ZERO, Vec3::ZERO)
            };
            keys.push((time, value, in_tangent, out_tangent));
        }
        if keys.is_empty() {
            return None;
        }
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut track = Self {
            times: Vec::with_capacity(keys.len()),
            values: Vec::with_capacity(keys.len()),
            in_tangents: if cubic { Vec::with_capacity(keys.len()) } else { Vec::new() },
            out_tangents: if cubic { Vec::with_capacity(keys.len()) } else { Vec::new() },
            interpolation,
        };
        for (time, value, in_t, out_t) in keys {
            track.times.push(time);
            track.values.push(value);
            if cubic {
                track.in_tangents.push(in_t);
                track.out_tangents.push(out_t);
            }
        }
        Some(track)
    }

    /// Build from glTF output arrays: `n` values for Step/Linear, or
    /// `[in_tangent, value, out_tangent]` triplets for CubicSpline.
    pub fn from_gltf(
        times: &[f32],
        outputs: &[[f32; 3]],
        interpolation: Interpolation,
    ) -> Option<Self> {
        let count = times.len();
        if count == 0 {
            return None;
        }
        if interpolation == Interpolation::CubicSpline {
            if outputs.len() < count * 3 {
                return None;
            }
            let values: Vec<Vec3> = (0..count)
                .map(|i| Vec3::from_array(outputs[i * 3 + 1]))
                .collect();
            let in_tangents: Vec<Vec3> = (0..count)
                .map(|i| Vec3::from_array(outputs[i * 3]))
                .collect();
            let out_tangents: Vec<Vec3> = (0..count)
                .map(|i| Vec3::from_array(outputs[i * 3 + 2]))
                .collect();
            Self::new(
                times.to_vec(),
                values,
                in_tangents,
                out_tangents,
                interpolation,
            )
        } else {
            let usable = count.min(outputs.len());
            let values: Vec<Vec3> = outputs[..usable]
                .iter()
                .map(|value| Vec3::from_array(*value))
                .collect();
            Self::new(
                times[..usable].to_vec(),
                values,
                Vec::new(),
                Vec::new(),
                interpolation,
            )
        }
    }

    pub fn duration(&self) -> f32 {
        self.times.last().copied().unwrap_or(0.0).max(0.0)
    }

    pub fn sample(&self, time: f32) -> Option<Vec3> {
        sample_vec3(
            &self.times,
            &self.values,
            &self.in_tangents,
            &self.out_tangents,
            self.interpolation,
            time,
        )
    }
}

#[derive(Clone, Debug)]
pub struct QuatTrack {
    pub times: Vec<f32>,
    pub values: Vec<Quat>,
    /// Cubic in-tangents per keyframe, stored raw (not normalized).
    pub in_tangents: Vec<Quat>,
    /// Cubic out-tangents per keyframe, stored raw (not normalized).
    pub out_tangents: Vec<Quat>,
    pub interpolation: Interpolation,
}

impl QuatTrack {
    pub fn new(
        times: Vec<f32>,
        values: Vec<Quat>,
        in_tangents: Vec<Quat>,
        out_tangents: Vec<Quat>,
        interpolation: Interpolation,
    ) -> Option<Self> {
        let count = times.len().min(values.len());
        if count == 0 {
            return None;
        }
        let cubic = interpolation == Interpolation::CubicSpline;
        let mut keys: Vec<(f32, Quat, Quat, Quat)> = Vec::with_capacity(count);
        for index in 0..count {
            let time = times[index];
            if !time.is_finite() {
                continue;
            }
            let value = normalize_quat(values[index]);
            let (in_tangent, out_tangent) = if cubic {
                let in_t = in_tangents.get(index).copied().unwrap_or(Quat::IDENTITY);
                let out_t = out_tangents.get(index).copied().unwrap_or(Quat::IDENTITY);
                (raw_quat(in_t.to_array()), raw_quat(out_t.to_array()))
            } else {
                (Quat::IDENTITY, Quat::IDENTITY)
            };
            keys.push((time, value, in_tangent, out_tangent));
        }
        if keys.is_empty() {
            return None;
        }
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut track = Self {
            times: Vec::with_capacity(keys.len()),
            values: Vec::with_capacity(keys.len()),
            in_tangents: if cubic { Vec::with_capacity(keys.len()) } else { Vec::new() },
            out_tangents: if cubic { Vec::with_capacity(keys.len()) } else { Vec::new() },
            interpolation,
        };
        for (time, value, in_t, out_t) in keys {
            track.times.push(time);
            track.values.push(value);
            if cubic {
                track.in_tangents.push(in_t);
                track.out_tangents.push(out_t);
            }
        }
        Some(track)
    }

    /// Build from glTF rotation output arrays (`[x, y, z, w]`). Cubic splines
    /// expect `[in_tangent, value, out_tangent]` triplets per keyframe.
    pub fn from_gltf(
        times: &[f32],
        outputs: &[[f32; 4]],
        interpolation: Interpolation,
    ) -> Option<Self> {
        let count = times.len();
        if count == 0 {
            return None;
        }
        if interpolation == Interpolation::CubicSpline {
            if outputs.len() < count * 3 {
                return None;
            }
            let values: Vec<Quat> = (0..count)
                .map(|i| raw_quat(outputs[i * 3 + 1]))
                .collect();
            let in_tangents: Vec<Quat> = (0..count)
                .map(|i| raw_quat(outputs[i * 3]))
                .collect();
            let out_tangents: Vec<Quat> = (0..count)
                .map(|i| raw_quat(outputs[i * 3 + 2]))
                .collect();
            Self::new(
                times.to_vec(),
                values,
                in_tangents,
                out_tangents,
                interpolation,
            )
        } else {
            let usable = count.min(outputs.len());
            let values: Vec<Quat> = outputs[..usable].iter().map(|v| raw_quat(*v)).collect();
            Self::new(
                times[..usable].to_vec(),
                values,
                Vec::new(),
                Vec::new(),
                interpolation,
            )
        }
    }

    pub fn duration(&self) -> f32 {
        self.times.last().copied().unwrap_or(0.0).max(0.0)
    }

    pub fn sample(&self, time: f32) -> Option<Quat> {
        sample_quat(
            &self.times,
            &self.values,
            &self.in_tangents,
            &self.out_tangents,
            self.interpolation,
            time,
        )
    }
}

fn find_segment(times: &[f32], time: f32) -> (usize, bool) {
    // Returns (segment_start_index, at_or_after_last).
    let count = times.len();
    if time <= times[0] {
        return (0, false);
    }
    if time >= times[count - 1] {
        return (count.saturating_sub(2), true);
    }
    for index in 0..count - 1 {
        if time < times[index + 1] {
            return (index, false);
        }
    }
    (count.saturating_sub(2), true)
}

fn sample_vec3(
    times: &[f32],
    values: &[Vec3],
    in_tangents: &[Vec3],
    out_tangents: &[Vec3],
    interpolation: Interpolation,
    time: f32,
) -> Option<Vec3> {
    let count = times.len().min(values.len());
    if count == 0 {
        return None;
    }
    if !time.is_finite() {
        return Some(values[0]);
    }
    if count == 1 {
        return Some(values[0]);
    }
    if time <= times[0] {
        return Some(values[0]);
    }
    if time >= times[count - 1] {
        return Some(values[count - 1]);
    }
    let (index, at_end) = find_segment(&times[..count], time);
    if at_end {
        return Some(values[count - 1]);
    }
    let t0 = times[index];
    let t1 = times[index + 1];
    let td = t1 - t0;
    if !(td > 1e-8) {
        return Some(values[index]);
    }
    let s = ((time - t0) / td).clamp(0.0, 1.0);
    match interpolation {
        Interpolation::Step => Some(values[index]),
        Interpolation::Linear => Some(values[index].lerp(values[index + 1], s)),
        Interpolation::CubicSpline => {
            if index + 1 >= in_tangents.len() || index >= out_tangents.len() {
                return Some(values[index].lerp(values[index + 1], s));
            }
            let s2 = s * s;
            let s3 = s2 * s;
            let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
            let h10 = s3 - 2.0 * s2 + s;
            let h01 = -2.0 * s3 + 3.0 * s2;
            let h11 = s3 - s2;
            // glTF 2.0 Appendix C: tangent terms scale by the segment duration.
            Some(
                values[index] * h00
                    + out_tangents[index] * (td * h10)
                    + values[index + 1] * h01
                    + in_tangents[index + 1] * (td * h11),
            )
        }
    }
}

fn sample_quat(
    times: &[f32],
    values: &[Quat],
    in_tangents: &[Quat],
    out_tangents: &[Quat],
    interpolation: Interpolation,
    time: f32,
) -> Option<Quat> {
    let count = times.len().min(values.len());
    if count == 0 {
        return None;
    }
    if !time.is_finite() {
        return Some(normalize_quat(values[0]));
    }
    if count == 1 {
        return Some(normalize_quat(values[0]));
    }
    if time <= times[0] {
        return Some(normalize_quat(values[0]));
    }
    if time >= times[count - 1] {
        return Some(normalize_quat(values[count - 1]));
    }
    let (index, at_end) = find_segment(&times[..count], time);
    if at_end {
        return Some(normalize_quat(values[count - 1]));
    }
    let t0 = times[index];
    let t1 = times[index + 1];
    let td = t1 - t0;
    if !(td > 1e-8) {
        return Some(normalize_quat(values[index]));
    }
    let s = ((time - t0) / td).clamp(0.0, 1.0);
    match interpolation {
        Interpolation::Step => Some(normalize_quat(values[index])),
        Interpolation::Linear => Some(slerp_shortest(values[index], values[index + 1], s)),
        Interpolation::CubicSpline => {
            if index + 1 >= in_tangents.len() || index >= out_tangents.len() {
                return Some(slerp_shortest(values[index], values[index + 1], s));
            }
            let s2 = s * s;
            let s3 = s2 * s;
            let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
            let h10 = s3 - 2.0 * s2 + s;
            let h01 = -2.0 * s3 + 3.0 * s2;
            let h11 = s3 - s2;
            let result = values[index] * h00
                + out_tangents[index] * (td * h10)
                + values[index + 1] * h01
                + in_tangents[index + 1] * (td * h11);
            Some(normalize_quat(result))
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AnimationClip {
    /// Optional clip name from glTF; reserved for clip browsers/tools.
    #[allow(dead_code)]
    pub name: String,
    pub duration: f32,
    pub translation_tracks: Vec<(usize, Vec3Track)>,
    pub rotation_tracks: Vec<(usize, QuatTrack)>,
    pub scale_tracks: Vec<(usize, Vec3Track)>,
}

impl AnimationClip {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            duration: 0.0,
            translation_tracks: Vec::new(),
            rotation_tracks: Vec::new(),
            scale_tracks: Vec::new(),
        }
    }

    pub fn add_translation(&mut self, joint: usize, track: Vec3Track) {
        self.translation_tracks.push((joint, track));
    }

    pub fn add_rotation(&mut self, joint: usize, track: QuatTrack) {
        self.rotation_tracks.push((joint, track));
    }

    pub fn add_scale(&mut self, joint: usize, track: Vec3Track) {
        self.scale_tracks.push((joint, track));
    }

    pub fn recompute_duration(&mut self) {
        let mut duration = 0.0f32;
        for (_, track) in &self.translation_tracks {
            duration = duration.max(track.duration());
        }
        for (_, track) in &self.rotation_tracks {
            duration = duration.max(track.duration());
        }
        for (_, track) in &self.scale_tracks {
            duration = duration.max(track.duration());
        }
        self.duration = if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
    }

    /// Evaluate the clip over the skeleton's rest pose at `time` seconds.
    pub fn sample(&self, skeleton: &Skeleton, time: f32) -> Vec<JointPose> {
        let mut poses = skeleton.rest_poses();
        for (joint, track) in &self.translation_tracks {
            if let (Some(pose), Some(value)) = (poses.get_mut(*joint), track.sample(time)) {
                pose.translation = value;
            }
        }
        for (joint, track) in &self.rotation_tracks {
            if let (Some(pose), Some(value)) = (poses.get_mut(*joint), track.sample(time)) {
                pose.rotation = value;
            }
        }
        for (joint, track) in &self.scale_tracks {
            if let (Some(pose), Some(value)) = (poses.get_mut(*joint), track.sample(time)) {
                pose.scale = value;
            }
        }
        poses
    }

    #[allow(dead_code)] // Public clip query reserved for games and tools.
    pub fn is_empty(&self) -> bool {
        self.translation_tracks.is_empty()
            && self.rotation_tracks.is_empty()
            && self.scale_tracks.is_empty()
    }
}

#[derive(Clone, Debug)]
struct PlaybackState {
    clip: Option<usize>,
    time: f32,
    looping: bool,
    speed: f32,
    paused: bool,
}

#[derive(Clone, Debug)]
struct BlendState {
    from_poses: Vec<JointPose>,
    elapsed: f32,
    duration: f32,
}

/// Per-entity animation player. Holds its own skeleton and clip data so game
/// code can keep one animator per animated entity without borrowing assets.
#[derive(Clone, Debug)]
pub struct Animator {
    skeleton: Skeleton,
    clips: Vec<AnimationClip>,
    playback: PlaybackState,
    blend: Option<BlendState>,
    local_poses: Vec<JointPose>,
    joint_globals: Vec<Mat4>,
    joint_matrices: Vec<Mat4>,
}

impl Animator {
    pub fn new(skeleton: Skeleton, clips: Vec<AnimationClip>) -> Self {
        let local_poses = skeleton.rest_poses();
        let mut animator = Self {
            skeleton,
            clips,
            playback: PlaybackState {
                clip: None,
                time: 0.0,
                looping: false,
                speed: 1.0,
                paused: false,
            },
            blend: None,
            local_poses,
            joint_globals: Vec::new(),
            joint_matrices: Vec::new(),
        };
        animator.recompute_pose();
        animator
    }

    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn clips(&self) -> &[AnimationClip] {
        &self.clips
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn current_clip(&self) -> Option<usize> {
        self.playback.clip
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn is_looping(&self) -> bool {
        self.playback.looping
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn is_paused(&self) -> bool {
        self.playback.paused
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn speed(&self) -> f32 {
        self.playback.speed
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn clip_time(&self) -> f32 {
        self.playback.time
    }

    /// Start `clip_index` from time 0 with no blend. Unknown clip indices are
    /// ignored.
    pub fn play(&mut self, clip_index: usize, looping: bool) {
        if clip_index >= self.clips.len() {
            return;
        }
        self.playback.clip = Some(clip_index);
        self.playback.time = 0.0;
        self.playback.looping = looping;
        self.blend = None;
        self.recompute_pose();
    }

    /// Blend from the current pose to `clip_index` over `duration` seconds.
    /// Zero, negative, or non-finite durations switch immediately.
    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn crossfade(&mut self, clip_index: usize, duration: f32, looping: bool) {
        if clip_index >= self.clips.len() {
            return;
        }
        let can_blend = duration.is_finite() && duration > 1e-6 && self.playback.clip.is_some();
        if can_blend {
            self.blend = Some(BlendState {
                from_poses: self.local_poses.clone(),
                elapsed: 0.0,
                duration,
            });
        } else {
            self.blend = None;
        }
        self.playback.clip = Some(clip_index);
        self.playback.time = 0.0;
        self.playback.looping = looping;
        self.recompute_pose();
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() {
            self.playback.speed = speed.clamp(-100.0, 100.0);
        }
    }

    #[allow(dead_code)] // Public animator API reserved for games and tools.
    pub fn set_paused(&mut self, paused: bool) {
        self.playback.paused = paused;
    }

    /// Advance playback and blending. Negative, non-finite, or huge `dt`
    /// values are clamped safely.
    pub fn update(&mut self, dt: f32) {
        if !dt.is_finite() {
            return;
        }
        let dt = dt.clamp(0.0, MAX_ANIMATION_DT);
        if self.playback.paused {
            return;
        }
        let Some(clip_index) = self.playback.clip else {
            if let Some(blend) = &mut self.blend {
                blend.elapsed += dt;
            }
            return;
        };
        let duration = self.clips[clip_index].duration;
        if duration > 1e-6 {
            self.playback.time += dt * self.playback.speed;
            if self.playback.looping {
                self.playback.time = self.playback.time.rem_euclid(duration);
            } else {
                self.playback.time = self.playback.time.clamp(0.0, duration);
            }
        } else {
            self.playback.time = 0.0;
        }
        if let Some(blend) = &mut self.blend {
            blend.elapsed += dt;
            if blend.duration <= 1e-6 || blend.elapsed >= blend.duration {
                self.blend = None;
            }
        }
        self.recompute_pose();
    }

    fn recompute_pose(&mut self) {
        let target = match self.playback.clip {
            Some(index) => self
                .clips
                .get(index)
                .map(|clip| clip.sample(&self.skeleton, self.playback.time))
                .unwrap_or_else(|| self.skeleton.rest_poses()),
            None => self.skeleton.rest_poses(),
        };
        self.local_poses = match &self.blend {
            Some(blend) => {
                let alpha = if blend.duration <= 1e-6 {
                    1.0
                } else {
                    (blend.elapsed / blend.duration).clamp(0.0, 1.0)
                };
                let count = target.len().max(blend.from_poses.len());
                let mut blended = Vec::with_capacity(count);
                for index in 0..count {
                    let from = blend
                        .from_poses
                        .get(index)
                        .copied()
                        .unwrap_or_default();
                    let to = target.get(index).copied().unwrap_or_default();
                    blended.push(JointPose::blend(&from, &to, alpha));
                }
                blended
            }
            None => target,
        };
        self.joint_globals = self.skeleton.local_to_global(&self.local_poses);
        self.joint_matrices = self
            .joint_globals
            .iter()
            .enumerate()
            .map(|(index, global)| {
                let inverse_bind = self
                    .skeleton
                    .joints
                    .get(index)
                    .map(|joint| joint.inverse_bind)
                    .unwrap_or(Mat4::IDENTITY);
                sanitize_mat4(*global * inverse_bind)
            })
            .collect();
    }

    /// Final skinning palette (`global_joint * inverse_bind`), in mesh-local
    /// space, ready for the renderer's joint palette SSBO.
    pub fn joint_matrices(&self) -> &[Mat4] {
        &self.joint_matrices
    }

    /// World-space joint positions for DebugDraw bone visualization.
    pub fn joint_world_positions(&self, model: Mat4) -> Vec<Vec3> {
        self.joint_globals
            .iter()
            .map(|global| model.transform_point3(global.w_axis.truncate()))
            .collect()
    }

    /// Mesh-world matrix of a joint for attaching props, weapons or particles
    /// to an animated bone. The entity `model` matrix is applied exactly once.
    #[allow(dead_code)] // Public bone-socket helper reserved for games and tools.
    pub fn bone_world_matrix(&self, joint_index: usize, model: Mat4) -> Option<Mat4> {
        self.joint_globals
            .get(joint_index)
            .map(|global| sanitize_mat4(model * *global))
    }
}

/// Conservative mesh-local radius around the mesh origin that bounds any
/// animated vertex: bind offset from its joint plus chain reach from the root.
pub fn compute_skin_radius(skeleton: &Skeleton, vertices: &[SkinnedVertex]) -> f32 {
    if vertices.is_empty() || skeleton.joints.is_empty() {
        return 0.0;
    }
    let globals = skeleton.local_to_global(&skeleton.rest_poses());
    let joint_positions: Vec<Vec3> = globals
        .iter()
        .map(|matrix| matrix.w_axis.truncate())
        .collect();
    let root_pos = joint_positions.first().copied().unwrap_or(Vec3::ZERO);
    let count = skeleton.joints.len();
    let mut chain_len = vec![0.0f32; count];
    let mut state = vec![0u8; count];
    for index in 0..count {
        compute_chain_len(index, &skeleton.joints, &joint_positions, &mut chain_len, &mut state);
    }
    let mut radius = 0.0f32;
    for vertex in vertices {
        let position = Vec3::from_array(vertex.pos);
        if !position.is_finite() {
            continue;
        }
        let max_weight = vertex
            .weights
            .iter()
            .copied()
            .fold(0.0f32, |acc, weight| if weight.is_finite() { acc.max(weight) } else { acc });
        let influencing: Vec<usize> = vertex
            .joints
            .iter()
            .zip(vertex.weights.iter())
            .filter(|(_, weight)| weight.is_finite() && **weight > 0.0)
            .map(|(joint, _)| *joint as usize)
            .filter(|joint| *joint < count)
            .collect();
        if influencing.is_empty() {
            let joint = vertex
                .joints
                .first()
                .copied()
                .map(|j| j as usize)
                .filter(|j| *j < count)
                .unwrap_or(0);
            let dist = (position - joint_positions[joint]).length()
                + chain_len[joint]
                + root_pos.length();
            if dist.is_finite() {
                radius = radius.max(dist);
            }
            continue;
        }
        if max_weight <= 0.0 {
            continue;
        }
        for joint in influencing {
            let dist = (position - joint_positions[joint]).length()
                + chain_len[joint]
                + root_pos.length();
            if dist.is_finite() {
                radius = radius.max(dist);
            }
        }
    }
    if radius.is_finite() && radius > 0.0 {
        radius
    } else {
        0.0
    }
}

fn compute_chain_len(
    index: usize,
    joints: &[Joint],
    joint_positions: &[Vec3],
    chain_len: &mut [f32],
    state: &mut [u8],
) -> f32 {
    if state[index] == 2 {
        return chain_len[index];
    }
    if state[index] == 1 {
        return 0.0;
    }
    state[index] = 1;
    let length = match joints[index].parent {
        Some(parent) if parent < joints.len() && parent != index => {
            let parent_len = compute_chain_len(parent, joints, joint_positions, chain_len, state);
            let bone = (joint_positions[index] - joint_positions[parent]).length();
            if bone.is_finite() {
                parent_len + bone
            } else {
                parent_len
            }
        }
        _ => 0.0,
    };
    state[index] = 2;
    chain_len[index] = length;
    length
}

/// Procedural 3-bone articulated rig used by the demo showcase and tests.
pub struct ProceduralRig {
    pub mesh: crate::renderer::buffers::SkinnedMeshData,
    pub skeleton: Skeleton,
    pub clips: Vec<AnimationClip>,
    pub skin_radius: f32,
}

fn push_box(
    vertices: &mut Vec<SkinnedVertex>,
    indices: &mut Vec<u32>,
    center: Vec3,
    half: Vec3,
    joint: u32,
) {
    let base = vertices.len() as u32;
    let h = half;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        // +Z
        ([0.0, 0.0, 1.0], [[-h.x, -h.y, h.z], [h.x, -h.y, h.z], [h.x, h.y, h.z], [-h.x, h.y, h.z]]),
        // -Z
        ([0.0, 0.0, -1.0], [[h.x, -h.y, -h.z], [-h.x, -h.y, -h.z], [-h.x, h.y, -h.z], [h.x, h.y, -h.z]]),
        // +X
        ([1.0, 0.0, 0.0], [[h.x, -h.y, h.z], [h.x, -h.y, -h.z], [h.x, h.y, -h.z], [h.x, h.y, h.z]]),
        // -X
        ([-1.0, 0.0, 0.0], [[-h.x, -h.y, -h.z], [-h.x, -h.y, h.z], [-h.x, h.y, h.z], [-h.x, h.y, -h.z]]),
        // +Y
        ([0.0, 1.0, 0.0], [[-h.x, h.y, h.z], [h.x, h.y, h.z], [h.x, h.y, -h.z], [-h.x, h.y, -h.z]]),
        // -Y
        ([0.0, -1.0, 0.0], [[-h.x, -h.y, -h.z], [h.x, -h.y, -h.z], [h.x, -h.y, h.z], [-h.x, -h.y, h.z]]),
    ];
    for (normal, corners) in faces {
        for (corner_index, corner) in corners.iter().enumerate() {
            let uv = match corner_index {
                0 => [0.0, 0.0],
                1 => [1.0, 0.0],
                2 => [1.0, 1.0],
                _ => [0.0, 1.0],
            };
            vertices.push(SkinnedVertex {
                pos: [center.x + corner[0], center.y + corner[1], center.z + corner[2]],
                color: [1.0, 1.0, 1.0],
                normal,
                uv,
                joints: [joint, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            });
        }
        let f = vertices.len() as u32 - 4;
        indices.extend_from_slice(&[f, f + 1, f + 2, f, f + 2, f + 3]);
    }
    let _ = base;
}

/// Build the procedural 3-bone waving/bobbing figure. Pure CPU, no assets.
pub fn procedural_rig() -> ProceduralRig {
    let root = Mat4::IDENTITY;
    let arm_global = Mat4::from_translation(Vec3::new(0.45, 0.9, 0.0));
    let forearm_global =
        Mat4::from_translation(Vec3::new(0.45, 0.9, 0.0) + Vec3::new(0.0, 0.6, 0.0));
    let joints = vec![
        Joint {
            name: "root".to_string(),
            parent: None,
            rest: JointPose::default(),
            inverse_bind: root.inverse(),
        },
        Joint {
            name: "arm".to_string(),
            parent: Some(0),
            rest: JointPose {
                translation: Vec3::new(0.45, 0.9, 0.0),
                ..JointPose::default()
            },
            inverse_bind: arm_global.inverse(),
        },
        Joint {
            name: "forearm".to_string(),
            parent: Some(1),
            rest: JointPose {
                translation: Vec3::new(0.0, 0.6, 0.0),
                ..JointPose::default()
            },
            inverse_bind: forearm_global.inverse(),
        },
    ];
    let skeleton = Skeleton::new(joints);

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    // Torso (joint 0).
    push_box(
        &mut vertices,
        &mut indices,
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::new(0.28, 0.5, 0.18),
        0,
    );
    // Upper arm (joint 1), y 0.9..1.5.
    push_box(
        &mut vertices,
        &mut indices,
        Vec3::new(0.45, 1.2, 0.0),
        Vec3::new(0.10, 0.30, 0.10),
        1,
    );
    // Forearm (joint 2), y 1.5..2.1.
    push_box(
        &mut vertices,
        &mut indices,
        Vec3::new(0.45, 1.8, 0.0),
        Vec3::new(0.09, 0.30, 0.09),
        2,
    );
    let mesh = crate::renderer::buffers::SkinnedMeshData { vertices, indices };

    let mut clip = AnimationClip::new("wave_bob");
    if let Some(track) = Vec3Track::new(
        vec![0.0, 1.0, 2.0],
        vec![
            Vec3::ZERO,
            Vec3::new(0.0, 0.12, 0.0),
            Vec3::ZERO,
        ],
        Vec::new(),
        Vec::new(),
        Interpolation::Linear,
    ) {
        clip.add_translation(0, track);
    }
    if let Some(track) = QuatTrack::new(
        vec![0.0, 1.0, 2.0],
        vec![
            Quat::from_rotation_z(0.12),
            Quat::from_rotation_z(-0.10),
            Quat::from_rotation_z(0.12),
        ],
        Vec::new(),
        Vec::new(),
        Interpolation::Linear,
    ) {
        clip.add_rotation(1, track);
    }
    if let Some(track) = QuatTrack::new(
        vec![0.0, 0.5, 1.0, 1.5, 2.0],
        vec![
            Quat::from_rotation_z(0.0),
            Quat::from_rotation_z(0.6),
            Quat::from_rotation_z(0.0),
            Quat::from_rotation_z(-0.6),
            Quat::from_rotation_z(0.0),
        ],
        Vec::new(),
        Vec::new(),
        Interpolation::Linear,
    ) {
        clip.add_rotation(2, track);
    }
    clip.recompute_duration();
    let clips = vec![clip];
    let skin_radius = compute_skin_radius(&skeleton, &mesh.vertices);
    ProceduralRig {
        mesh,
        skeleton,
        clips,
        skin_radius,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_bone_skeleton() -> Skeleton {
        let j0 = Mat4::IDENTITY;
        let j1 = Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0));
        let j2 = Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0));
        Skeleton::new(vec![
            Joint {
                name: "root".into(),
                parent: None,
                rest: JointPose::default(),
                inverse_bind: j0.inverse(),
            },
            Joint {
                name: "mid".into(),
                parent: Some(0),
                rest: JointPose {
                    translation: Vec3::new(0.0, 1.0, 0.0),
                    ..JointPose::default()
                },
                inverse_bind: j1.inverse(),
            },
            Joint {
                name: "tip".into(),
                parent: Some(1),
                rest: JointPose {
                    translation: Vec3::new(0.0, 1.0, 0.0),
                    ..JointPose::default()
                },
                inverse_bind: j2.inverse(),
            },
        ])
    }

    #[test]
    fn hierarchy_propagates_and_inverse_bind_gives_identity_at_rest() {
        let skeleton = three_bone_skeleton();
        let rest = skeleton.rest_poses();
        let palette = skeleton.skin_palette(&rest);
        for matrix in &palette {
            let identity = Mat4::IDENTITY;
            for (a, b) in matrix.to_cols_array().iter().zip(identity.to_cols_array().iter()) {
                assert!((a - b).abs() < 1e-5, "rest palette should be identity");
            }
        }
        // Rotate the middle joint 90 degrees around Z: the tip moves from
        // (0, 2, 0) to (-1, 1, 0) in mesh-local space.
        let mut poses = rest.clone();
        poses[1].rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let globals = skeleton.local_to_global(&poses);
        let tip = globals[2].transform_point3(Vec3::ZERO);
        assert!((tip - Vec3::new(-1.0, 1.0, 0.0)).length() < 1e-4, "tip was {tip:?}");
        // Tip palette moves the bind-space tip point (0, 2, 0) by the same delta.
        let palette = skeleton.skin_palette(&poses);
        let moved = palette[2].transform_point3(Vec3::new(0.0, 2.0, 0.0));
        assert!((moved - Vec3::new(-1.0, 1.0, 0.0)).length() < 1e-4, "moved was {moved:?}");
        // Children list is complete.
        assert_eq!(skeleton.children_of(0), &[1]);
        assert_eq!(skeleton.children_of(1), &[2]);
        assert_eq!(skeleton.parent(2), Some(1));
    }

    #[test]
    fn step_linear_and_cubic_interpolation_are_accurate() {
        let times = vec![0.0, 2.0];
        let values = vec![Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)];

        let step = Vec3Track::new(times.clone(), values.clone(), vec![], vec![], Interpolation::Step)
            .unwrap();
        assert_eq!(step.sample(1.9), Some(Vec3::ZERO));
        assert_eq!(step.sample(2.0), Some(Vec3::new(4.0, 0.0, 0.0)));

        let linear =
            Vec3Track::new(times.clone(), values.clone(), vec![], vec![], Interpolation::Linear)
                .unwrap();
        assert_eq!(linear.sample(1.0), Some(Vec3::new(2.0, 0.0, 0.0)));
        assert_eq!(linear.sample(-5.0), Some(Vec3::ZERO));
        assert_eq!(linear.sample(99.0), Some(Vec3::new(4.0, 0.0, 0.0)));

        // Cubic spline: non-zero out-tangent 1.0 at the first key only. With
        // segment duration td = 2.0 the midpoint is value 2.0 + h10 * td * 1.0
        // = 2.25, not 2.125 (which unscaled normalized t would give).
        let tangent = Vec3::new(1.0, 0.0, 0.0);
        let cubic = Vec3Track::new(
            times,
            values,
            vec![Vec3::ZERO, Vec3::ZERO],
            vec![tangent, Vec3::ZERO],
            Interpolation::CubicSpline,
        )
        .unwrap();
        let mid = cubic.sample(1.0).unwrap();
        assert!((mid.x - 2.25).abs() < 1e-5, "td-scaled midpoint was {mid:?}");
        assert!((mid.x - 2.125).abs() > 0.1, "tangent must scale by td, not normalized t");

        // Single keyframe falls back to a constant value; empty tracks are none.
        let single = Vec3Track::new(
            vec![1.0],
            vec![Vec3::new(7.0, 0.0, 0.0)],
            vec![],
            vec![],
            Interpolation::CubicSpline,
        )
        .unwrap();
        assert_eq!(single.sample(0.0), Some(Vec3::new(7.0, 0.0, 0.0)));
        assert_eq!(single.sample(5.0), Some(Vec3::new(7.0, 0.0, 0.0)));
        assert!(Vec3Track::new(vec![], vec![], vec![], vec![], Interpolation::Linear).is_none());
    }

    #[test]
    fn rotation_slerp_uses_shortest_path_and_normalizes() {
        let a = Quat::from_rotation_z(0.0);
        // Same rotation with negated quaternion must blend the short way.
        let b = -Quat::from_rotation_z(0.6);
        let mid = slerp_shortest(a, b, 0.5);
        let expected = Quat::from_rotation_z(0.3);
        assert!(mid.dot(expected).abs() > 0.999, "mid was {mid:?}");
        // Non-unit input still yields a unit result.
        let non_unit = Quat::from_xyzw(0.0, 0.0, 3.0, 3.0);
        let result = slerp_shortest(non_unit, Quat::from_rotation_z(1.0), 0.5);
        assert!((result.length() - 1.0).abs() < 1e-5);
        // Zero quaternion falls back to identity rather than NaN.
        let zero = slerp_shortest(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), a, 0.5);
        assert!(zero.is_finite() && (zero.length() - 1.0).abs() < 1e-5);

        // Cubic rotation spline interpolates components then normalizes.
        let keys = vec![
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.38268343, 0.92387953],
        ];
        let track =
            QuatTrack::from_gltf(&[0.0, 1.0], &keys, Interpolation::Linear).unwrap();
        let q = track.sample(0.5).unwrap();
        assert!((q.length() - 1.0).abs() < 1e-5);

        let cubic_outputs = vec![
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.2, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.70710677, 0.70710677],
            [0.0, 0.0, -0.2, 0.0],
        ];
        let cubic = QuatTrack::from_gltf(
            &[0.0, 2.0],
            &cubic_outputs,
            Interpolation::CubicSpline,
        )
        .unwrap();
        let mid = cubic.sample(1.0).unwrap();
        assert!(mid.is_finite() && (mid.length() - 1.0).abs() < 1e-5);
        assert!(mid.z > 0.25, "td-scaled quaternion tangent should bend the result: {mid:?}");
    }

    #[test]
    fn crossfade_blends_loops_clamps_speed_and_dt() {
        let skeleton = three_bone_skeleton();

        // Clip 0 moves joint 0 right over 2 seconds.
        let mut clip_a = AnimationClip::new("a");
        clip_a.add_translation(
            0,
            Vec3Track::new(
                vec![0.0, 2.0],
                vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)],
                vec![],
                vec![],
                Interpolation::Linear,
            )
            .unwrap(),
        );
        clip_a.recompute_duration();
        // Clip 1 moves joint 0 up over 1 second.
        let mut clip_b = AnimationClip::new("b");
        clip_b.add_translation(
            0,
            Vec3Track::new(
                vec![0.0, 1.0],
                vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)],
                vec![],
                vec![],
                Interpolation::Linear,
            )
            .unwrap(),
        );
        clip_b.recompute_duration();

        let mut animator = Animator::new(skeleton.clone(), vec![clip_a.clone(), clip_b.clone()]);
        assert_eq!(animator.joint_matrices().len(), 3);
        animator.play(0, true);
        animator.update(1.0);
        // wrap after looping past 2 seconds
        animator.update(1.25);
        assert!((animator.clip_time() - 0.25).abs() < 1e-5);
        assert!(animator.joint_matrices().iter().all(|m| m.is_finite()));

        // Non-looping clamps at duration.
        animator.play(0, false);
        animator.set_paused(false);
        animator.update(10.0);
        assert!((animator.clip_time() - 2.0).abs() < 1e-5);

        // Pause stops time; speed scales it.
        animator.set_paused(true);
        let paused_time = animator.clip_time();
        animator.update(0.2);
        assert_eq!(animator.clip_time(), paused_time);
        animator.set_paused(false);
        animator.set_speed(2.0);
        animator.play(1, false);
        animator.update(0.1);
        assert!((animator.clip_time() - 0.2).abs() < 1e-5);
        animator.set_speed(f32::NAN);
        assert_eq!(animator.speed(), 2.0);
        // dt guards
        let before = animator.clip_time();
        animator.update(f32::NAN);
        animator.update(-5.0);
        assert!((animator.clip_time() - before).abs() < 1e-5);
        animator.update(1e30);
        assert!(animator.clip_time() <= 1.0 + 1e-4);

        // Crossfade from clip A pose into clip B.
        let mut animator = Animator::new(skeleton, vec![clip_a.clone(), clip_b.clone()]);
        animator.play(0, false);
        animator.update(0.1);
        let start = animator.joint_globals[0].transform_point3(Vec3::ZERO);
        animator.crossfade(1, 1.0, false);
        let at_start = animator.joint_globals[0].transform_point3(Vec3::ZERO);
        assert!((at_start - start).length() < 1e-4, "crossfade starts from current pose");
        animator.update(0.5);
        animator.update(0.1);
        let mid = animator.joint_globals[0].transform_point3(Vec3::ZERO);
        assert!(mid.x > 0.02 && mid.y > 0.0, "crossfade blends both axes: {mid:?}");
        animator.crossfade(0, 0.0, false);
        assert!(animator.joint_matrices().iter().all(|m| m.is_finite()));
        animator.crossfade(99, 1.0, false);
        assert_eq!(animator.current_clip(), Some(0));
    }

    #[test]
    fn bone_world_matrix_and_joint_positions_attach_correctly() {
        let skeleton = three_bone_skeleton();
        let mut poses = skeleton.rest_poses();
        poses[1].rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let mut clip = AnimationClip::new("pose");
        clip.add_rotation(
            1,
            QuatTrack::new(
                vec![0.0, 1.0],
                vec![poses[1].rotation, poses[1].rotation],
                vec![],
                vec![],
                Interpolation::Step,
            )
            .unwrap(),
        );
        clip.recompute_duration();
        let mut animator = Animator::new(skeleton, vec![clip]);
        animator.play(0, true);
        animator.update(0.5);

        let model = Mat4::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(5.0, 0.0, 0.0),
        );
        let world = animator.bone_world_matrix(2, model).unwrap();
        let world_pos = animator.joint_world_positions(model);
        let attached = world.transform_point3(Vec3::ZERO);
        assert!((attached - world_pos[2]).length() < 1e-4);
        // Joint 2 is at local (0,2,0) before rotation around X; after scale 2
        // and model transform, the origin model point maps to (5,0,0).
        let root_world = animator.bone_world_matrix(0, model).unwrap();
        assert!((root_world.transform_point3(Vec3::ZERO) - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-4);
        assert!(animator.bone_world_matrix(99, model).is_none());
    }

    #[test]
    fn skin_radius_and_procedural_rig_are_valid() {
        let rig = procedural_rig();
        assert_eq!(rig.skeleton.joint_count(), 3);
        assert_eq!(rig.mesh.vertices.len(), 72);
        assert_eq!(rig.mesh.indices.len(), 108);
        assert!(rig.skin_radius > 1.0);
        assert!(!rig.clips.is_empty());
        assert_eq!(rig.clips[0].duration, 2.0);
        let joint_count = rig.skeleton.joint_count() as u32;
        for vertex in &rig.mesh.vertices {
            assert!(vertex.joints.iter().all(|joint| *joint < joint_count));
            let sum: f32 = vertex.weights.iter().sum();
            assert!((sum - 1.0).abs() < 1e-5);
            assert!(vertex.pos.iter().all(|v| v.is_finite()));
        }
        let mut animator = Animator::new(rig.skeleton.clone(), rig.clips.clone());
        animator.play(0, true);
        for _ in 0..20 {
            animator.update(0.11);
            assert!(animator.joint_matrices().iter().all(|m| m.is_finite()));
        }
    }

    #[test]
    fn weights_normalization_handles_zero_sum_and_non_finite() {
        // Mirrors the loader's weight normalization contract.
        fn normalize(joints: [u32; 4], weights: [f32; 4], joint_count: usize) -> ([u32; 4], [f32; 4]) {
            let mut w = weights;
            for value in &mut w {
                if !value.is_finite() || *value < 0.0 {
                    *value = 0.0;
                }
            }
            let sum = w.iter().sum::<f32>();
            if !(sum > 1e-8) {
                return ([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
            }
            for value in &mut w {
                *value /= sum;
            }
            let mut j = joints;
            for joint in &mut j {
                if (*joint as usize) >= joint_count || (*joint as usize) >= MAX_JOINTS_PER_SKIN {
                    *joint = 0;
                }
            }
            (j, w)
        }
        let (j, w) = normalize([5, 2, 1, 0], [0.0, 0.0, 0.0, 0.0], 3);
        assert_eq!(j, [0, 0, 0, 0]);
        assert_eq!(w, [1.0, 0.0, 0.0, 0.0]);
        let (j, w) = normalize([5, 1, 2, 9], [0.2, 0.3, 0.5, 0.0], 3);
        assert_eq!(j, [0, 1, 2, 0]);
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        let (_, w) = normalize([0, 1, 0, 0], [f32::NAN, 0.25, 0.75, -1.0], 3);
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn skeleton_clamps_excess_joints_and_bad_parents() {
        let mut joints = Vec::new();
        for index in 0..(MAX_JOINTS_PER_SKIN + 10) {
            joints.push(Joint {
                name: format!("j{index}"),
                parent: if index == 0 { Some(999) } else { Some(index - 1) },
                rest: JointPose::default(),
                inverse_bind: Mat4::IDENTITY,
            });
        }
        let skeleton = Skeleton::new(joints);
        assert_eq!(skeleton.joint_count(), MAX_JOINTS_PER_SKIN);
        assert_eq!(skeleton.parent(0), None);
        let poses = skeleton.rest_poses();
        let palette = skeleton.skin_palette(&poses);
        assert_eq!(palette.len(), MAX_JOINTS_PER_SKIN);
        assert!(palette.iter().all(|m| m.is_finite()));
    }
}

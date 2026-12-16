use glam::Vec3;

/// Standard MMD scale factor: 1 MMD unit ≈ 0.08 meters (12.5 MMD units = 1 meter).
pub const MMD_TO_METERS: f32 = 0.08;

/// Converts an MMD left-handed Y-up position into Jolt right-handed Y-up meters.
#[inline]
pub fn mmd_to_jolt_position(mmd_pos: Vec3) -> Vec3 {
    Vec3::new(
        mmd_pos.x * MMD_TO_METERS,
        mmd_pos.y * MMD_TO_METERS,
        -mmd_pos.z * MMD_TO_METERS,
    )
}

/// Converts a Jolt right-handed Y-up meter position back into MMD left-handed units.
#[inline]
pub fn jolt_to_mmd_position(jolt_pos: Vec3) -> Vec3 {
    let inv = 1.0 / MMD_TO_METERS;
    Vec3::new(jolt_pos.x * inv, jolt_pos.y * inv, -jolt_pos.z * inv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coord_roundtrip_is_exact() {
        let p = Vec3::new(12.5, 20.0, -5.0);
        let jolt = mmd_to_jolt_position(p);
        let back = jolt_to_mmd_position(jolt);
        assert!((p - back).length() < 1e-5);
    }
}

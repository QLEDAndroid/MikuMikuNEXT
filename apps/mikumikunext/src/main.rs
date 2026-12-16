use anyhow::Result;
use mmn_core::ProjectMetadata;
use mmn_physics::{NullPhysicsWorld, PhysicsWorld};
use mmn_render::RaycastSettings;
use mmn_ui::WorkspacePreset;

fn main() -> Result<()> {
    tracing_subscriber::fmt::init();
    let project = ProjectMetadata::default();
    let physics = NullPhysicsWorld::default();
    let raycast = RaycastSettings::default();
    let preset = WorkspacePreset::Animate;

    println!("MikuMikuNEXT M0 Bootstrap");
    println!("  Project : {} ({} FPS)", project.title, project.fps);
    println!("  Physics : {}", physics.backend_name());
    println!(
        "  Raycast : {:?} (shadow={}px)",
        raycast.tonemap, raycast.shadow_cascade_res
    );
    println!("  UI Mode : {:?}", preset);
    println!("Next step: Implement Milestone M1 in MILESTONES.md.");
    Ok(())
}

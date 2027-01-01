//! Player camera samples from the controller and its pawn in a Source 2 replay.

use dotadem::{Entities, Entity};
use dotaoss_proto::{ReplayCamera, SlotId, Vec2, limits::MAX_SEATS};
use rustc_hash::FxHashMap;

use crate::fields::{PosPaths, f32_to_fixed, paths, read_player_id, source2_cell_coordinate};

pub(crate) fn samples(
    entities: &Entities,
    controllers: &FxHashMap<i32, i32>,
    slots: &FxHashMap<i32, SlotId>,
) -> [Option<ReplayCamera>; MAX_SEATS] {
    let mut samples = [None; MAX_SEATS];
    let mut controllers: Vec<_> = controllers.keys().copied().collect();
    controllers.sort_unstable();
    for index in controllers {
        let Some((slot, view)) = u32::try_from(index)
            .ok()
            .and_then(|index| entities.get(index))
            .and_then(|controller| sample(entities, controller, slots))
        else {
            continue;
        };
        if let Some(camera) = samples.get_mut(usize::from(slot.index())) {
            camera.get_or_insert(view);
        }
    }
    samples
}

fn sample(
    entities: &Entities,
    controller: &Entity,
    slots: &FxHashMap<i32, SlotId>,
) -> Option<(SlotId, ReplayCamera)> {
    if !controller.is_active() || entities.class_of(controller)?.name() != "CDOTAPlayerController" {
        return None;
    }
    let [player, pawn, zoom] = paths(
        entities,
        controller.class_id(),
        ["m_nPlayerID", "m_hPawn", "m_flCameraZoomAmount"],
    );
    let player = read_player_id(controller, player.as_ref())?;
    let slot = *slots.get(&player)?;
    let zoom = controller.f32(zoom.as_ref()?).filter(|v| v.is_finite())?;
    let pawn = entities.by_handle(controller.handle_at(pawn.as_ref()?)?)?;
    if !pawn.is_active() || entities.class_of(pawn)?.name() != "CDOTAPlayerPawn" {
        return None;
    }
    let [pawn_player, cell_z, vec_z] = paths(
        entities,
        pawn.class_id(),
        [
            "m_nPlayerID",
            "CBodyComponent.m_cellZ",
            "CBodyComponent.m_vecZ",
        ],
    );
    if read_player_id(pawn, pawn_player.as_ref()) != Some(player) {
        return None;
    }
    let (x, y) = PosPaths::resolve(entities, pawn.class_id()).read_source2(entities, pawn)?;
    let ground = source2_cell_coordinate(pawn.u32(cell_z.as_ref()?)?, pawn.f32(vec_z.as_ref()?)?);
    if !ground.is_finite() {
        return None;
    }
    Some((
        slot,
        ReplayCamera::DotaEye {
            eye: Vec2 {
                x: f32_to_fixed(x as f32),
                y: f32_to_fixed(y as f32),
            },
            ground: f32_to_fixed(ground as f32),
            zoom: f32_to_fixed(zoom),
        },
    ))
}

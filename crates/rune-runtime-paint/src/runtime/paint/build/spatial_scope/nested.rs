use rune_runtime::runtime::{RuntimeCore, paint::inh::InhCold};

use super::super::scroll_pose::{PaintBuildScrollPoseCoreExt, rigid::PaintBuildScrollPoseRigidCoreExt};

type Pending<'a> = (&'a [[f64; 2]], &'a [[f32; 2]]);

// A containment origin and its scroll offset must round together on the moving axis.
#[inline]
pub(super) fn splits_rounding(origin: [f32; 2], drawn: [f64; 2], scale: f32) -> bool {
    (0..2).any(|axis| drawn[axis] != 0.0 && (origin[axis] * scale).fract() != 0.0)
}

#[inline]
pub(super) fn local_phase(next: &mut InhCold, parent: &InhCold) {
    // The spatial node adds the rigid phase. Local geometry still subtracts the exact reflow before rounding.
    next.in_scroll = next.snap_phase_exact != 0.0 || next.snap_shift_int != 0;
    next.scroll_dy_err = parent.scroll_dy_err;
    next.scroll_rigid_err = parent.scroll_rigid_err;
    next.snap_phase = parent.snap_phase;
    next.snap_phase_err = parent.snap_phase_err;
}

#[allow(clippy::too_many_arguments)]
pub(in crate::runtime::paint::build) fn step(
    rt: &mut RuntimeCore, i: usize, before: &InhCold, next: &mut InhCold, rigid: [f32; 2],
    scroll_y: (Option<f64>, bool), s: f32, parent: u16, pending: Option<Pending<'_>>,
) {
    let sid = usize::from(parent);
    if sid == 0 || scroll_y.0.is_none() || !rt.paint.spatial.entries[sid].anc_scroll[1]
        || rt.reduced_motion || rt.snaps_scroll_y(s)
    {
        rt.step_node_rigid_glide(i, before, next, rigid, scroll_y, s);
        return;
    }

    // Spatial scopes store local geometry. Step the glide on the combined pixel phase,
    // including the parent's current correction, just as the unflattened paint path does.
    let entries = &rt.paint.spatial.entries;
    let mut offset_y = 0.0;
    let mut phase_y = 0.0;
    let mut owner = sid;
    while owner != 0 {
        let entry = &entries[owner];
        if !entry.is_scroll() {
            return rt.step_node_rigid_glide(i, before, next, rigid, scroll_y, s);
        }
        offset_y += pending.map_or(entry.offset_pt, |(offsets, _)| offsets[owner])[1];
        phase_y += entry.snap_phase_px[1];
        owner = usize::from(entry.parent);
    }

    let parent = &entries[sid];
    let mut inherited;
    let before = if !parent.snap_int[1] && !before.rigid_gliding[1] {
        inherited = *before;
        inherited.rigid_gliding[1] = true;
        next.rigid_gliding[1] = true;
        next.rigid_corr[1] = pending.map_or(parent.rigid_corr_px, |(_, corr)| corr[sid])[1];
        &inherited
    } else {
        before
    };
    let local = (next.scroll_rigid_err, next.snap_phase_err);
    next.scroll_rigid_err += offset_y;
    next.snap_phase_err += phase_y;
    rt.step_node_rigid_glide(i, before, next, rigid, scroll_y, s);
    (next.scroll_rigid_err, next.snap_phase_err) = local;
}

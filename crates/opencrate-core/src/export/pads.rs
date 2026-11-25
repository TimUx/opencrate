// SPDX-License-Identifier: GPL-3.0-or-later
//! Assignment of cues to the 8 cue pads and 8 saved-loop slots of programs that keep them
//! separate (Serato, Engine DJ).

use crate::model::{Cue, CueKind, HOT_CUE_SLOTS};

/// Saved-loop slots of Serato and Engine DJ.
pub(crate) const LOOP_SLOTS: u8 = 8;

/// Hot cues keep their pad; memory cues (and hot cues whose pad is taken) fill the free pads.
/// Loops go to the loop slots: loops on a pad keep that number, others fill free slots.
/// Load cue and fades are not assigned. Both lists are sorted by slot.
/// `(slot, cue)` pairs.
pub(crate) type Slots<'a> = Vec<(u8, &'a Cue)>;

pub(crate) fn assign(cues: &[Cue]) -> (Slots<'_>, Slots<'_>) {
    let mut hot: Slots<'_> = Vec::new();
    let mut used = [false; HOT_CUE_SLOTS as usize];
    let mut placed = vec![false; cues.len()];
    for (i, c) in cues.iter().enumerate() {
        if c.kind == CueKind::HotCue
            && let Some(s) = c
                .slot
                .filter(|&s| s < HOT_CUE_SLOTS && !used[usize::from(s)])
        {
            used[usize::from(s)] = true;
            placed[i] = true;
            hot.push((s, c));
        }
    }
    for (i, c) in cues.iter().enumerate() {
        let wanted = c.kind == CueKind::Memory || (c.kind == CueKind::HotCue && !placed[i]);
        if wanted && let Some(s) = used.iter().position(|u| !u) {
            used[s] = true;
            hot.push((s as u8, c));
        }
    }
    let mut loops: Slots<'_> = Vec::new();
    let mut lused = [false; LOOP_SLOTS as usize];
    let mut ordered: Vec<&Cue> = cues
        .iter()
        .filter(|c| c.kind == CueKind::Loop && c.length_sec > 0.0)
        .collect();
    ordered.sort_by_key(|c| c.slot.is_none());
    for c in ordered {
        let idx = c
            .slot
            .filter(|&s| s < LOOP_SLOTS && !lused[usize::from(s)])
            .map(usize::from)
            .or_else(|| lused.iter().position(|u| !u));
        if let Some(i) = idx {
            lused[i] = true;
            loops.push((i as u8, c));
        }
    }
    hot.sort_by_key(|h| h.0);
    loops.sort_by_key(|l| l.0);
    (hot, loops)
}

/// Descriptions of cues that do not fit into `program`'s 8 pads / 8 loop slots.
pub(crate) fn dropped(cues: &[Cue], program: &str) -> Vec<String> {
    let (hot, loops) = assign(cues);
    let n_hot = cues
        .iter()
        .filter(|c| matches!(c.kind, CueKind::HotCue | CueKind::Memory))
        .count();
    let n_loops = cues
        .iter()
        .filter(|c| c.kind == CueKind::Loop && c.length_sec > 0.0)
        .count();
    let mut out = Vec::new();
    if n_hot > hot.len() {
        out.push(format!(
            "{} cue(s) do not fit on {program}'s 8 pads",
            n_hot - hot.len()
        ));
    }
    if n_loops > loops.len() {
        out.push(format!(
            "{} loop(s) do not fit into {program}'s 8 saved loops",
            n_loops - loops.len()
        ));
    }
    out
}

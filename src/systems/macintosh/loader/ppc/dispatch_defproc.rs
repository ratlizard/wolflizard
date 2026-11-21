//! Calls into an application's own window definition function.
//!
//! The native Window Manager here draws window frames itself. An application
//! can instead supply its own WDEF: a 'WDEF' resource whose code the Window
//! Manager calls with a message (Macintosh Toolbox Essentials (1992),
//! pp. 4-121 to 4-130). A PowerPC application commonly ships a six-byte stub
//! resource and patches it at run time into a 68K `JMP` (`$4EF9`) to a
//! routine descriptor for its native definition function; Cythera does this
//! for 'WDEF' 1000 to 1003 in `TWDEFRegister`.
//!
//! Frame drawing happens deep inside synchronous helpers, which cannot call
//! guest code. So a window whose procID names an application WDEF is only
//! noted when its frame would be drawn; once the import that drew it has
//! finished, the noted windows' definition functions are called with
//! `wDraw` as nested guest calls, and the import's own result is returned
//! after the last one.
use super::*;
use std::cell::RefCell;

/// WDEF messages (Macintosh Toolbox Essentials (1992), pp. 4-122 to 4-130).
pub(super) const WDEF_DRAW: u32 = 0;
pub(super) const WDEF_CALC_REGIONS: u32 = 2;
pub(super) const WDEF_NEW: u32 = 3;

#[derive(Clone, Copy)]
struct DefProcCall {
    target: PpcCallbackTarget,
    args: [u32; 7],
    arg_count: usize,
    /// The port to make current for the call (an LDEF draws in its list's
    /// port).
    port: Option<u32>,
    /// A Rect to place on the guest stack, passed as the third argument.
    rect: Option<(i16, i16, i16, i16)>,
}

impl DefProcCall {
    fn new(target: PpcCallbackTarget, args: &[u32], port: Option<u32>) -> Self {
        let mut all = [0; 7];
        all[..args.len()].copy_from_slice(args);
        Self {
            target,
            args: all,
            arg_count: args.len(),
            port,
            rect: None,
        }
    }
}

/// LDEF messages (More Macintosh Toolbox (1993), pp. 4-99 to 4-103).
pub(super) const LDEF_DRAW: u32 = 1;

/// One cell for an application LDEF to draw.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PpcLdefCall {
    pub(super) list: u32,
    pub(super) message: u32,
    pub(super) select: bool,
    /// The cell's rectangle in the list port's local coordinates.
    pub(super) rect: (i16, i16, i16, i16),
    /// (row, column).
    pub(super) cell: (i16, i16),
    pub(super) data_offset: u16,
    pub(super) data_len: u16,
    pub(super) port: u32,
}

/// Whether an 'LDEF' is the 68K shell Cythera ships as LDEF 128: on lInitMsg
/// it clears the list's refCon, and for every other message it calls the
/// procedure the application has since stored there, with the LDEF's own
/// arguments. The emulator makes that call itself.
pub(super) fn ppc_ldef_is_refcon_shell(code: &[u8]) -> bool {
    code.get(4..8) == Some(b"LDEF")
        && code.windows(4).any(|window| window == [0x24, 0x68, 0x00, 0x3C])
}

pub(super) fn ppc_register_list_proc(list: u32, refcon_shell: bool) {
    APP_LDEF_LISTS.with(|lists| {
        let mut lists = lists.borrow_mut();
        if refcon_shell {
            lists.insert(list);
        } else {
            lists.remove(&list);
        }
    });
}

pub(super) fn ppc_list_has_app_ldef(list: u32) -> bool {
    APP_LDEF_LISTS.with(|lists| lists.borrow().contains(&list))
}

pub(super) fn ppc_forget_list(list: u32) {
    APP_LDEF_LISTS.with(|lists| lists.borrow_mut().remove(&list));
    PENDING_LDEF_CALLS.with(|pending| pending.borrow_mut().retain(|call| call.list != list));
}

pub(super) fn ppc_note_app_ldef_call(call: PpcLdefCall) {
    PENDING_LDEF_CALLS.with(|pending| {
        let mut pending = pending.borrow_mut();
        pending.retain(|queued| !(queued.list == call.list && queued.cell == call.cell));
        pending.push(call);
    });
}

/// FindWindow on a window with an application WDEF: ask the WDEF (wHit,
/// Macintosh Toolbox Essentials (1992), pp. 4-122 and 4-131) once the import
/// has finished. Its answer plus 2 is FindWindow's part code (inContent is
/// wInContent + 2, inGrow wInGrow + 2); wNoHit makes it inDesk with no
/// window. Cythera's To Do and Journal drawers answer wInGrow on their
/// title, and the drawer is opened by the resize that follows.
pub(super) fn ppc_note_app_wdef_hit(window: u32, point: u32, window_out: u32) {
    PENDING_HIT_TEST.with(|slot| {
        *slot.borrow_mut() = Some(PendingHitTest {
            kind: HitTestKind::Window,
            target: window,
            point,
            out: window_out,
        })
    });
}

/// wHit (Macintosh Toolbox Essentials (1992), p. 4-131).
const WDEF_HIT: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitTestKind {
    Window,
    /// TrackGoAway's answer: whether the release is in wInGoAway.
    GoAway,
}

/// TrackGoAway on a window with an application WDEF: the standard close
/// box's geometry means nothing there, so once the button is up ask the WDEF
/// (wHit) whether the release is in its go-away part (wInGoAway, 4).
pub(super) fn ppc_note_app_wdef_go_away(window: u32, point: u32) {
    PENDING_HIT_TEST.with(|slot| {
        *slot.borrow_mut() = Some(PendingHitTest {
            kind: HitTestKind::GoAway,
            target: window,
            point,
            out: 0,
        })
    });
}

#[derive(Clone, Copy)]
struct PendingHitTest {
    kind: HitTestKind,
    target: u32,
    point: u32,
    out: u32,
}

struct DefProcCallState {
    /// The current port when the calls began; the Window Manager restores it
    /// after calling a definition function, which may leave its own port set.
    saved_port: u32,
    /// A word pair to put back once the call in flight returns.
    restore: Option<(u32, u32)>,
    import_pc: u32,
    final_lr: u32,
    restore_rtoc: u32,
    /// The stack pointer at the import; calls that need a Rect on the
    /// stack place it below this, and it is restored at the end.
    saved_sp: u32,
    /// The import's argument registers, which the calls clobber; a yielding
    /// import is dispatched again with them.
    saved_args: [u32; 8],
    calls: Vec<DefProcCall>,
    next: usize,
    completion: PpcImportAction,
    /// Set when the last call is a WDEF wHit whose answer is the import's
    /// result, with the import's window pointer to clear on no hit (0 for
    /// none).
    part_result: Option<(HitTestKind, u32)>,
}

thread_local! {
    /// Windows whose windowDefProc now holds their application WDEF's
    /// resource handle, with the procID the native side kept there before.
    static APP_WDEF_WINDOWS: RefCell<std::collections::HashMap<u32, i16>> =
        RefCell::new(std::collections::HashMap::new());
    static PENDING_WDEF_DRAWS: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
    static AUTO_POSITIONS: RefCell<std::collections::HashMap<u32, PendingAutoPosition>> =
        RefCell::new(std::collections::HashMap::new());
    static PENDING_HIT_TEST: RefCell<Option<PendingHitTest>> = const { RefCell::new(None) };
    /// Lists whose LDEF is the refCon shell.
    static APP_LDEF_LISTS: RefCell<std::collections::HashSet<u32>> =
        RefCell::new(std::collections::HashSet::new());
    static PENDING_LDEF_CALLS: RefCell<Vec<PpcLdefCall>> = const { RefCell::new(Vec::new()) };
    static DEF_PROC_STACK: RefCell<Vec<DefProcCallState>> = const { RefCell::new(Vec::new()) };
    static PORT_TO_RESTORE: RefCell<Option<u32>> = const { RefCell::new(None) };
    /// ClipAbove for the next WDEF draw (Some(window)), or Some(0) to open
    /// the Window Manager port's clip again.
    static CLIP_ABOVE: RefCell<Option<u32>> = const { RefCell::new(None) };
}

/// Resource IDs from 128 up are the application's; the system's WDEFs are
/// 0 and 1 (and the Appearance ones below 128).
pub(super) fn ppc_proc_id_names_app_wdef(proc_id: i16) -> bool {
    (proc_id as u16 >> 4) >= 128
}

pub(super) fn ppc_app_wdef_window_proc_id(window: u32) -> Option<i16> {
    APP_WDEF_WINDOWS.with(|windows| windows.borrow().get(&window).copied())
}

/// A dialog placed by its template's positioning code, waiting for its
/// window's structure region: the position word, the screen's width and
/// height and the menu bar's height.
#[derive(Clone, Copy)]
pub(super) struct PendingAutoPosition {
    pub(super) position: u16,
    /// The front window's content when the dialog was created, for the
    /// parent-relative positions.
    pub(super) parent: Option<(i16, i16, i16, i16)>,
    pub(super) screen_width: i32,
    pub(super) screen_height: i32,
    pub(super) menu_bar_height: i32,
}

/// Record a dialog that its template places automatically. The Dialog
/// Manager places the window by its structure region (Macintosh Toolbox
/// Essentials (1992), p. 6-152), which an application WDEF computes only at
/// wCalcRgns, after the dialog is made; the window is placed once more then.
pub(super) fn ppc_note_dialog_auto_position(window: u32, pending: PendingAutoPosition) {
    if crate::dialog_manager::normalize_dialog_position_method(pending.position).is_some() {
        AUTO_POSITIONS.with(|map| map.borrow_mut().insert(window, pending));
    }
}

/// After an application WDEF has computed a window's regions: if the window
/// waits for automatic placement, place it by the structure region the WDEF
/// computed, and return whether it moved (its regions are then stale).
fn ppc_place_by_app_structure(
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
    window: u32,
) -> bool {
    let Some(pending) = AUTO_POSITIONS.with(|map| map.borrow_mut().remove(&window)) else {
        return false;
    };
    let rgn = |memory: &mut PpcSectionMem, offset: u32| {
        memory
            .read_u32_be(window.wrapping_add(offset))
            .and_then(|handle| ppc_read_rgn_bbox(memory, handle))
            .filter(|rect| rect.0 < rect.2 && rect.1 < rect.3)
    };
    let (Some(structure), Some(content)) = (rgn(memory, 114), rgn(memory, 118)) else {
        return false;
    };
    let placed = crate::dialog_manager::evaluate_dialog_position_bounds(
        content,
        pending.position,
        Some(structure),
        pending.parent,
        pending.screen_width,
        pending.screen_height,
        pending.menu_bar_height,
    );
    if placed.0 == content.0 && placed.1 == content.1 {
        return false;
    }
    if ppc_trace_defproc_enabled() {
        eprintln!(
            "[PPC-DEFPROC] auto-position window=${window:08X} structure={structure:?} content={content:?} -> ({}, {})",
            placed.0, placed.1
        );
    }
    super::dispatch_window::ppc_move_window_coordinates(memory, window_list, &mut [], window, placed.1, placed.0)
        .is_some()
}

/// Forget a disposed window; true when it had an application WDEF.
pub(super) fn ppc_forget_app_wdef_window(window: u32) -> bool {
    AUTO_POSITIONS.with(|map| map.borrow_mut().remove(&window));
    PENDING_WDEF_DRAWS.with(|pending| pending.borrow_mut().retain(|(w, _)| *w != window));
    APP_WDEF_WINDOWS.with(|windows| windows.borrow_mut().remove(&window).is_some())
}

/// Whether a WDEF call waits to run after the current import. An
/// application's control definitions draw after it
/// (dispatch_control_definition), as the Window Manager draws a window's
/// frame before the Control Manager draws in it.
pub(super) fn ppc_has_pending_wdef_calls() -> bool {
    PENDING_WDEF_DRAWS.with(|pending| !pending.borrow().is_empty())
}

/// Whether this engine calls `window`'s application WDEF: one it has sent
/// wNew, or one whose 'WDEF' resource is a 68K JMP to a routine descriptor,
/// as Cythera's patched stub is. Upstream's definition continuation
/// (`dispatch_control_definition`) sends the messages of every other
/// application WDEF, and none to these, so no definition is called twice.
pub(super) fn ppc_engine_calls_window_definition(
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
    vfs_resources: &[PpcVfsResourceRecord],
    window: u32,
    rtoc: u32,
) -> bool {
    if ppc_app_wdef_window_proc_id(window).is_some() {
        return true;
    }
    let proc_id = ppc_window_proc_id(window_list, window);
    ppc_proc_id_names_app_wdef(proc_id)
        && ppc_app_def_proc_target(
            memory,
            vfs_resources,
            u32::from_be_bytes(*b"WDEF"),
            (proc_id as u16 >> 4) as i16,
            rtoc,
        )
        .is_some()
}

/// Drops the pending calls to WDEFs this engine cannot call, which
/// `ppc_begin_pending_def_procs` would drop too, so that upstream's
/// continuation does not wait behind them for those windows' messages.
pub(super) fn ppc_drop_wdef_calls_without_target(
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
    vfs_resources: &[PpcVfsResourceRecord],
    rtoc: u32,
) {
    let pending = PENDING_WDEF_DRAWS.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
    let kept: Vec<_> = pending
        .into_iter()
        .filter(|&(window, _)| {
            ppc_engine_calls_window_definition(memory, window_list, vfs_resources, window, rtoc)
        })
        .collect();
    PENDING_WDEF_DRAWS.with(|slot| *slot.borrow_mut() = kept);
}

pub(super) fn ppc_note_app_wdef_draw(window: u32) {
    ppc_note_app_wdef_message(window, WDEF_DRAW);
}

/// Queue a message for a window's application WDEF, once per import.
pub(super) fn ppc_note_app_wdef_message(window: u32, message: u32) {
    PENDING_WDEF_DRAWS.with(|pending| {
        let mut pending = pending.borrow_mut();
        if pending.contains(&(window, message)) {
            return;
        }
        // Regions are computed before the window is drawn with them.
        let before_draw = (message == WDEF_CALC_REGIONS)
            .then(|| pending.iter().position(|&entry| entry == (window, WDEF_DRAW)))
            .flatten();
        match before_draw {
            Some(index) => pending.insert(index, (window, message)),
            None => pending.push((window, message)),
        }
    });
}

/// The native definition function a patched 'WDEF' stub jumps to.
fn ppc_app_def_proc_handle(
    vfs_resources: &[PpcVfsResourceRecord],
    res_type: u32,
    res_id: i16,
) -> Option<u32> {
    vfs_resources
        .iter()
        .find(|record| record.res_type == res_type && record.res_id == res_id && record.handle != 0)
        .map(|record| record.handle)
}

fn ppc_app_def_proc_target(
    memory: &mut PpcSectionMem,
    vfs_resources: &[PpcVfsResourceRecord],
    res_type: u32,
    res_id: i16,
    default_rtoc: u32,
) -> Option<PpcCallbackTarget> {
    let handle = ppc_app_def_proc_handle(vfs_resources, res_type, res_id)?;
    if ppc_trace_defproc_enabled() {
        let records: Vec<String> = vfs_resources
            .iter()
            .filter(|record| record.res_type == res_type && record.res_id == res_id)
            .map(|record| format!("ref={} handle=${:08X}", record.ref_num, record.handle))
            .collect();
        let code = memory.read_u32_be(handle).unwrap_or(0);
        eprintln!(
            "[PPC-DEFPROC] resolve {res_id}: {records:?} code=${code:08X} word=${:04X} rd=${:08X}",
            memory.read_u16_be(code).unwrap_or(0),
            memory.read_u32_be(code.wrapping_add(2)).unwrap_or(0)
        );
    }
    let code = memory.read_u32_be(handle).filter(|ptr| *ptr != 0)?;
    if memory.read_u16_be(code)? != 0x4EF9 {
        return None;
    }
    let descriptor = memory.read_u32_be(code.wrapping_add(2)).filter(|ptr| *ptr != 0)?;
    let target = ppc_resolve_callback_target(memory, descriptor, default_rtoc, None)?;
    memory.read_u32_be(target.entry)?;
    Some(target)
}

fn ppc_next_def_proc_call(
    cpu: &mut PpcCpu,
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
) -> Option<PpcImportAction> {
    DEF_PROC_STACK.with(|stack| {
        let mut stack = stack.borrow_mut();
        loop {
            let state = stack.last_mut()?;
            if let Some((address, value)) = state.restore.take() {
                let _ = memory.write_u32_be(address, value);
                // The call that returned computed a window's regions: a
                // dialog waiting for placement moves by them, and has its
                // regions computed again where it now is.
                let done = state.calls[state.next - 1];
                if done.port.is_none()
                    && done.args[2] == WDEF_CALC_REGIONS
                    && ppc_place_by_app_structure(memory, window_list, done.args[1])
                {
                    state.calls.insert(state.next, done);
                }
            }
            if state.next >= state.calls.len() {
                let state = stack.pop().expect("state present");
                // The last call was a WDEF's wHit: its answer is the part
                // code the import returns.
                let completion = match state.part_result {
                    Some((kind, out)) => {
                        let answer = cpu.gpr[3] as u16 as i16;
                        let part = match kind {
                            HitTestKind::Window if answer > 0 => answer + 2,
                            HitTestKind::Window => 0,
                            HitTestKind::GoAway => i16::from(answer == 4),
                        };
                        if part == 0 && out != 0 {
                            let _ = memory.write_u32_be(out, 0);
                        }
                        PpcImportAction::Return(u32::from(part as u16))
                    }
                    None => state.completion,
                };
                PORT_TO_RESTORE.with(|slot| *slot.borrow_mut() = Some(state.saved_port));
                CLIP_ABOVE.with(|slot| *slot.borrow_mut() = Some(0));
                cpu.lr = state.final_lr;
                cpu.gpr[1] = state.saved_sp;
                cpu.gpr[2] = state.restore_rtoc;
                cpu.gpr[3..11].copy_from_slice(&state.saved_args);
                return Some(completion);
            }
            let call = state.calls[state.next];
            state.next += 1;
            if let Some(port) = call.port {
                PORT_TO_RESTORE.with(|slot| *slot.borrow_mut() = Some(port));
            }
            // Macintosh Toolbox Essentials (1992), 4-118: before a WDEF
            // draws, the Window Manager port is clipped to the window's
            // structure less the windows in front (ClipAbove).
            if call.port.is_none() && call.args[2] == WDEF_DRAW {
                CLIP_ABOVE.with(|slot| *slot.borrow_mut() = Some(call.args[1]));
            }
            // A WDEF computing regions takes the window's global origin from
            // portBits.bounds (GrafPort offsets 8 and 10), which in a
            // CGrafPort is where grafVars lives. For the length of the call
            // put the colour port's PixMap bounds there, as a basic port
            // would hold them, and restore the handle afterwards.
            if call.port.is_none() && call.args[2] == WDEF_CALC_REGIONS {
                let window = call.args[1];
                let bounds = memory
                    .read_u32_be(window.wrapping_add(2))
                    .and_then(|pix_map| memory.read_u32_be(pix_map))
                    .and_then(|pix_map| memory.read_u32_be(pix_map.wrapping_add(6)));
                if let (Some(bounds), Some(saved)) =
                    (bounds, memory.read_u32_be(window.wrapping_add(8)))
                {
                    state.restore = Some((window.wrapping_add(8), saved));
                    let _ = memory.write_u32_be(window.wrapping_add(8), bounds);
                }
            }
            if ppc_trace_defproc_enabled() {
                let window = call.args[1];
                let bbox = |memory: &mut PpcSectionMem, rgn_handle: u32| -> String {
                    memory
                        .read_u32_be(rgn_handle)
                        .and_then(|ptr| ppc_read_rect(memory, ptr.wrapping_add(2)))
                        .map_or("-".to_string(), |r| format!("{:?}", r))
                };
                let port = PPC_MAIN_GWORLD;
                let clip = memory.read_u32_be(port.wrapping_add(PPC_CGRAF_PORT_CLIP_RGN_OFFSET)).unwrap_or(0);
                let vis = memory.read_u32_be(port.wrapping_add(PPC_CGRAF_PORT_VIS_RGN_OFFSET)).unwrap_or(0);
                let pix_bounds = memory
                    .read_u32_be(window.wrapping_add(2))
                    .and_then(|pix_map| memory.read_u32_be(pix_map))
                    .and_then(|pix_map| ppc_read_rect(memory, pix_map.wrapping_add(6)));
                let port_rect = ppc_read_rect(memory, window.wrapping_add(16));
                eprintln!("[PPC-DEFPROC]   pixmap bounds={pix_bounds:?} portRect={port_rect:?}");
                let struc = memory.read_u32_be(window.wrapping_add(114)).unwrap_or(0);
                let cont = memory.read_u32_be(window.wrapping_add(118)).unwrap_or(0);
                eprintln!(
                    "[PPC-DEFPROC] call message={} window=${window:08X} dataHandle=${:08X} visible={} wmgr clip={} vis={} struc={} cont={}",
                    call.args[2],
                    memory.read_u32_be(window.wrapping_add(130)).unwrap_or(0),
                    memory.read_u8(window.wrapping_add(110)).unwrap_or(0),
                    bbox(memory, clip),
                    bbox(memory, vis),
                    bbox(memory, struc),
                    bbox(memory, cont),
                );
            }
            let restore_rtoc = state.restore_rtoc;
            let mut args = call.args;
            cpu.gpr[1] = state.saved_sp;
            if let Some((top, left, bottom, right)) = call.rect {
                // Below the import caller's frame, clear of the linkage and
                // parameter areas the callee will write.
                let sp = state.saved_sp.wrapping_sub(128) & !15;
                let rect = sp.wrapping_add(96);
                for (offset, value) in [(0, top), (2, left), (4, bottom), (6, right)] {
                    let _ = memory.write_u16_be(rect + offset, value as u16);
                }
                args[2] = rect;
                cpu.gpr[1] = sp;
            }
            if install_powerpc_call_arguments(cpu, memory, &args[..call.arg_count]).is_none() {
                continue;
            }
            return GuestCallEffect::call_guest(
                GuestCallRequest::new(GuestCallTarget {
                    isa: GuestIsa::PowerPc,
                    entry: call.target.entry,
                    rtoc: call.target.rtoc,
                }),
                GuestCallContinuation::to_powerpc(
                    PPC_GUEST_CALL_RETURN_PC,
                    cpu.pc,
                    restore_rtoc,
                    PpcNativeReturnGpr3::Preserve,
                ),
            )
            .into_ppc_import_action();
        }
    })
}

/// Called before an import is dispatched: when a definition call begun by
/// this same import has returned, run the next one or finish the import.
pub(super) fn ppc_resume_def_proc_calls(
    cpu: &mut PpcCpu,
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
) -> Option<PpcImportAction> {
    let resuming = cpu.lr == cpu.pc
        && DEF_PROC_STACK.with(|stack| {
            stack
                .borrow()
                .last()
                .is_some_and(|state| state.import_pc == cpu.pc)
        });
    if !resuming {
        return None;
    }
    ppc_next_def_proc_call(cpu, memory, window_list)
}

/// Called after an import is dispatched: when it would have drawn the frame
/// of a window with an application WDEF, call that WDEF now, then return
/// the import's own result.
/// The port to make current again once a batch of definition calls is done.
pub(super) fn ppc_take_clip_above() -> Option<u32> {
    CLIP_ABOVE.with(|slot| slot.borrow_mut().take())
}

pub(super) fn ppc_take_port_to_restore() -> Option<u32> {
    PORT_TO_RESTORE.with(|slot| slot.borrow_mut().take())
}

pub(super) fn ppc_begin_pending_def_procs(
    cpu: &mut PpcCpu,
    memory: &mut PpcSectionMem,
    window_list: &SharedProcessWindowList,
    vfs_resources: &[PpcVfsResourceRecord],
    action: Option<PpcImportAction>,
    current_port: u32,
) -> Option<PpcImportAction> {
    let pending = PENDING_WDEF_DRAWS.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
    let pending_lists =
        PENDING_LDEF_CALLS.with(|pending| std::mem::take(&mut *pending.borrow_mut()));
    let pending_test = PENDING_HIT_TEST.with(|slot| slot.borrow_mut().take());
    if pending.is_empty()
        && pending_lists.is_empty()
        && pending_test.is_none()
    {
        return action;
    }
    let completion = match action {
        // A yield leaves the CPU at the import slot, so the calls can run
        // first: ModalDialog draws its controls on an update event and then
        // waits, and would otherwise never return to let them be drawn.
        Some(
            action @ (PpcImportAction::Return(_)
            | PpcImportAction::ReturnPreserve
            | PpcImportAction::Yield(_)),
        ) => action,
        // Anything else (a guest call of the import's own, a halt) keeps its
        // meaning; the frames are drawn at a later import.
        other => {
            PENDING_WDEF_DRAWS.with(|slot| slot.borrow_mut().extend(pending));
            PENDING_LDEF_CALLS.with(|slot| slot.borrow_mut().extend(pending_lists));
            PENDING_HIT_TEST.with(|slot| *slot.borrow_mut() = pending_test);
            return other;
        }
    };
    let wdef = u32::from_be_bytes(*b"WDEF");
    let calls: Vec<DefProcCall> = pending
        .into_iter()
        .filter_map(|(window, message)| {
            let proc_id = ppc_window_proc_id(window_list, window);
            let res_id = (proc_id as u16 >> 4) as i16;
            let var_code = u32::from(proc_id as u16 & 0x000F);
            let target = ppc_app_def_proc_target(memory, vfs_resources, wdef, res_id, cpu.gpr[2]);
            // Macintosh Toolbox Essentials (1992), p. 4-70: windowDefProc
            // is the handle to the WDEF. An application WDEF may identify
            // itself by that handle (Cythera's TWDEFRegister does), so it
            // must be the resource's own handle before wNew; the procID the
            // native side stored there is kept aside.
            if message == WDEF_NEW && target.is_some() {
                if let Some(handle) = ppc_app_def_proc_handle(vfs_resources, wdef, res_id) {
                    APP_WDEF_WINDOWS.with(|windows| windows.borrow_mut().insert(window, proc_id));
                    let _ = memory.write_u32_be(window.wrapping_add(126), handle);
                }
            }
            if ppc_trace_defproc_enabled() {
                eprintln!(
                    "[PPC-DEFPROC] WDEF {res_id} var={var_code} window=${window:08X} message={message} target={}",
                    target.map_or("none".to_string(), |t| format!("${:08X}", t.entry))
                );
            }
            let target = target?;
            Some(DefProcCall::new(target, &[var_code, window, message, 0], None))
        })
        .collect();
    let mut calls = calls;
    // LDEF(lMessage, lSelect, lRect, lCell, lDataOffset, lDataLen, lHandle),
    // through the procedure in the list's refCon, as the shell calls it.
    let rtoc = cpu.gpr[2];
    calls.extend(pending_lists.into_iter().filter_map(|call| {
        let list_ptr = memory.read_u32_be(call.list).filter(|ptr| *ptr != 0)?;
        let refcon = memory.read_u32_be(list_ptr + 60).filter(|refcon| *refcon != 0)?;
        let target = ppc_resolve_callback_target(memory, refcon, rtoc, None)?;
        if ppc_trace_defproc_enabled() {
            eprintln!(
                "[PPC-DEFPROC] LDEF list=${:08X} refCon=${refcon:08X} entry=${:08X} rtoc=${:08X} msg={} cell={:?} rect={:?} data={}+{}",
                call.list, target.entry, target.rtoc, call.message, call.cell, call.rect, call.data_offset, call.data_len
            );
        }
        let cell = (u32::from(call.cell.0 as u16) << 16) | u32::from(call.cell.1 as u16);
        let mut def_call = DefProcCall::new(
            target,
            &[
                call.message,
                u32::from(call.select),
                0,
                cell,
                u32::from(call.data_offset),
                u32::from(call.data_len),
                call.list,
            ],
            Some(call.port),
        );
        def_call.rect = Some(call.rect);
        Some(def_call)
    }));
    // The hit test goes last, so that its answer is in r3 when the batch
    // ends.
    let mut part_result = None;
    if let Some(pending) = pending_test {
        let test = match pending.kind {
            HitTestKind::Window | HitTestKind::GoAway => {
                let proc_id = ppc_window_proc_id(window_list, pending.target);
                let res_id = (proc_id as u16 >> 4) as i16;
                let var_code = u32::from(proc_id as u16 & 0x000F);
                ppc_app_def_proc_target(memory, vfs_resources, wdef, res_id, cpu.gpr[2]).map(
                    |target| {
                        DefProcCall::new(
                            target,
                            &[var_code, pending.target, WDEF_HIT, pending.point],
                            None,
                        )
                    },
                )
            }
        };
        if let Some(test) = test {
            calls.push(test);
            part_result = Some((pending.kind, pending.out));
        }
    }
    if calls.is_empty() {
        return Some(completion);
    }
    DEF_PROC_STACK.with(|stack| {
        stack.borrow_mut().push(DefProcCallState {
            import_pc: cpu.pc,
            final_lr: cpu.lr,
            restore_rtoc: cpu.gpr[2],
            saved_sp: cpu.gpr[1],
            saved_args: cpu.gpr[3..11].try_into().expect("eight argument registers"),
            calls,
            next: 0,
            completion,
            part_result,
            restore: None,
            saved_port: current_port,
        })
    });
    ppc_next_def_proc_call(cpu, memory, window_list).or(Some(completion))
}

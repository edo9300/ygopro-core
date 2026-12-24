//! The `Group` script library. Upstream: `libgroup.cpp`. Only the functions ported so far.

use crate::ids::{CardId, GroupId};
use crate::lua_fn;
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ObjKind, ObjRef, ScriptError, State};
use crate::script::GroupData;

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut crate::api::Duel, ScriptError> {
    cx.context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))
}

/// Pushes a group (a weak reference, so Lua may collect it) as a result.
fn push_group(cx: &mut Cx<'_>, id: GroupId) -> Result<(), ScriptError> {
    let handle = cx.register_object(ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(())
}

/// `Group.CreateGroup(...)` / `Group.FromCards(...)`: nil arguments are skipped, anything else
/// must be a card.
fn create_group_lua(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let mut cards = Vec::new();
    for i in 1..=cx.arg_count() {
        if !cx.is_nil(i) {
            cards.push(CardId::from_lua(cx, i)?);
        }
    }
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group:GetCount()`.
fn get_count(cx: &mut Cx<'_>, g: GroupId) -> Result<u32, ScriptError> {
    Ok(u32::try_from(duel(cx)?.group_slice(g).len()).unwrap_or(u32::MAX))
}
lua_fn!(get_count_lua = get_count(g: GroupId));

/// `Group:Clone()`: a new group with the same cards.
fn clone(cx: &mut Cx<'_>, g: GroupId) -> Result<(), ScriptError> {
    let cards = duel(cx)?.group_cards(g);
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)
}
lua_fn!(clone_lua = clone(g: GroupId));

/// `Group:KeepAlive()` returns the group itself.
fn keep_alive(cx: &mut Cx<'_>, g: GroupId) -> Result<(), ScriptError> {
    let handle = duel(cx)?.group_handle(g);
    cx.push_object(&handle);
    Ok(())
}
lua_fn!(keep_alive_lua = keep_alive(g: GroupId));

/// `Group:DeleteGroup()` does nothing.
fn delete_group(_: &mut Cx<'_>, _: GroupId) -> Result<(), ScriptError> {
    Ok(())
}
lua_fn!(delete_group_lua = delete_group(g: GroupId));

fn group<'a>(cx: &'a mut Cx<'_>, id: GroupId) -> Result<&'a mut GroupData, ScriptError> {
    duel(cx)?
        .group_mut(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))
}

/// A card or a group argument. Upstream: `lua_get_card_or_group`.
enum CardOrGroup {
    Card(CardId),
    Group(GroupId),
}

fn card_or_group(cx: &Cx<'_>, idx: i32) -> Result<CardOrGroup, ScriptError> {
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(ObjKind::Card, id)) => Ok(CardOrGroup::Card(CardId(id))),
        Some(ObjRef::Live(ObjKind::Group, id)) => Ok(CardOrGroup::Group(GroupId(id))),
        _ => Err(cx.param_error_for(idx, "Card\" or \"Group")),
    }
}

fn push_self(cx: &mut Cx<'_>, g: GroupId) -> Result<Flow, ScriptError> {
    let handle = duel(cx)?.group_handle(g);
    cx.push_object(&handle);
    Ok(Flow::Return)
}

fn cards_of(cx: &mut Cx<'_>, arg: &CardOrGroup) -> Result<Vec<CardId>, ScriptError> {
    Ok(match *arg {
        CardOrGroup::Card(c) => vec![c],
        CardOrGroup::Group(g) => duel(cx)?.group_cards(g),
    })
}

/// The cards of `g` without the exception (a card or group, or nothing) at argument `idx`.
fn without_exception(cx: &mut Cx<'_>, g: GroupId, idx: i32) -> Result<Vec<CardId>, ScriptError> {
    if cx.is_nil(idx) {
        return Ok(duel(cx)?.group_cards(g));
    }
    let ex = card_or_group(cx, idx)?;
    let duel = duel(cx)?;
    let cards = duel.group_slice(g).iter().copied();
    Ok(match ex {
        CardOrGroup::Card(ex) => cards.filter(|&c| c != ex).collect(),
        CardOrGroup::Group(ex) => {
            let ex = duel.group_slice(ex);
            cards.filter(|c| !ex.contains(c)).collect()
        }
    })
}

fn cards_of_arg(cx: &mut Cx<'_>, idx: i32) -> Result<Vec<CardId>, ScriptError> {
    let arg = card_or_group(cx, idx)?;
    cards_of(cx, &arg)
}

/// Runs the filter at argument 2 over `cards` with the extra arguments from `first_extra`.
fn matching(
    cx: &mut Cx<'_>,
    cards: &[CardId],
    first_extra: i32,
    stop_at: Option<usize>,
) -> Result<Vec<CardId>, ScriptError> {
    matching_at(cx, 2, cards, first_extra, stop_at)
}

/// [`matching`] with the filter at argument `filter` (`Group:FilterSelect` takes it third).
fn matching_at(
    cx: &mut Cx<'_>,
    filter: i32,
    cards: &[CardId],
    first_extra: i32,
    stop_at: Option<usize>,
) -> Result<Vec<CardId>, ScriptError> {
    if !cx.is_function(filter) {
        return Err(cx.param_error_for(filter, "Function"));
    }
    let extra = (cx.arg_count() - first_extra + 1).max(0);
    let mut found = Vec::new();
    for &c in cards {
        let h = duel(cx)?.card_handle(c);
        match cx.check_matching(filter, &h, first_extra, extra) {
            Ok(true) => {
                found.push(c);
                if stop_at.is_some_and(|n| found.len() >= n) {
                    break;
                }
            }
            Ok(false) => {}
            Err(lines) => {
                for m in lines {
                    duel(cx)?.log_from_script(&m);
                }
            }
        }
    }
    Ok(found)
}

/// `Group:Filter(f, exception, ...)`: a new group of the matching cards.
fn filter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let cards = without_exception(cx, g, 3)?;
    let found = matching(cx, &cards, 4, None)?;
    let id = duel(cx)?.new_group(found);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group:FilterCount(f, exception, ...)`.
fn filter_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let cards = without_exception(cx, g, 3)?;
    let n = matching(cx, &cards, 4, None)?.len();
    cx.push_integer(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// `Group:IsExists(f, count, exception, ...)`.
fn is_exists(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(4)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let count = u16::from_lua(cx, 3)? as usize;
    let cards = without_exception(cx, g, 4)?;
    let n = matching(cx, &cards, 5, Some(count.max(1)))?.len();
    cx.push_boolean(n >= count);
    Ok(Flow::Return)
}

/// Reads the filter's per-card integer for every card of `g`; errors are logged and count as 0.
fn operation_values(cx: &mut Cx<'_>, g: GroupId) -> Result<Vec<(CardId, i64)>, ScriptError> {
    operation_values_from(cx, g, 3)
}

/// Like [`operation_values`], with the extra arguments starting at stack index `first_extra`.
fn operation_values_from(
    cx: &mut Cx<'_>,
    g: GroupId,
    first_extra: i32,
) -> Result<Vec<(CardId, i64)>, ScriptError> {
    operation_values_at(cx, g, 2, first_extra)
}

/// [`operation_values_from`] with the function at argument `fi`.
fn operation_values_at(
    cx: &mut Cx<'_>,
    g: GroupId,
    fi: i32,
    first_extra: i32,
) -> Result<Vec<(CardId, i64)>, ScriptError> {
    let cards = duel(cx)?.group_cards(g);
    operation_values_for(cx, &cards, fi, first_extra)
}

/// The filter at `fi` applied to `cards` (`get_operation_value`) with extra arguments from `first_extra`.
fn operation_values_for(
    cx: &mut Cx<'_>,
    cards: &[CardId],
    fi: i32,
    first_extra: i32,
) -> Result<Vec<(CardId, i64)>, ScriptError> {
    if !cx.is_function(fi) {
        return Err(cx.param_error_for(fi, "Function"));
    }
    let extra = (cx.arg_count() - (first_extra - 1)).max(0);
    let mut out = Vec::new();
    for &c in cards {
        let h = duel(cx)?.card_handle(c);
        let v = match cx.operation_value(fi, &h, first_extra, extra) {
            Ok(v) => v,
            Err(lines) => {
                for m in lines {
                    duel(cx)?.log_from_script(&m);
                }
                0
            }
        };
        out.push((c, v));
    }
    Ok(out)
}

/// `Group:GetClassCount(f, ...)`: how many distinct values the filter returns.
fn get_class_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let values: std::collections::BTreeSet<i64> = operation_values(cx, g)?
        .into_iter()
        .map(|(_, v)| v)
        .collect();
    cx.push_integer(i64::try_from(values.len()).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// `Group:GetClass(f, ...)`: the distinct values the filter returns, ascending, as a table.
fn get_class(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let values: std::collections::BTreeSet<i64> = operation_values(cx, g)?
        .into_iter()
        .map(|(_, v)| v)
        .collect();
    let pairs: Vec<(i64, i64)> = values
        .into_iter()
        .enumerate()
        .map(|(i, v)| (i as i64 + 1, v))
        .collect();
    cx.push_integer_map(&pairs);
    Ok(Flow::Return)
}

/// `Group:GetBinClassCount(f, ...)`: the population count of the OR of the filter's values.
fn get_bin_class_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let bits = operation_values(cx, g)?
        .into_iter()
        .fold(0u64, |acc, (_, v)| acc | v as u64);
    cx.push_integer(i64::from(bits.count_ones()));
    Ok(Flow::Return)
}

/// `field::check_with_sum_limit`.
fn sum_limit(
    mats: &[u32],
    acc: i32,
    mut index: usize,
    count: i32,
    min: i32,
    max: i32,
    should_continue: &mut bool,
) -> bool {
    if count > max {
        return false;
    }
    while index < mats.len() {
        let (op1, op2) = (
            (mats[index] & 0xffff) as i32,
            ((mats[index] >> 16) & 0xffff) as i32,
        );
        if (op1 == acc || op2 == acc) && count >= min {
            return true;
        }
        index += 1;
        if acc > op1 && sum_limit(mats, acc - op1, index, count + 1, min, max, should_continue) {
            return true;
        }
        if op2 != 0
            && acc > op2
            && sum_limit(mats, acc - op2, index, count + 1, min, max, should_continue)
        {
            return true;
        }
    }
    if count + 1 < min {
        *should_continue = false;
    }
    false
}

/// `field::check_with_sum_greater_limit`.
fn sum_greater_limit(mats: &[u32], acc: i32, mut index: usize, opmin: i32) -> bool {
    while index < mats.len() {
        let (op1, op2) = (
            (mats[index] & 0xffff) as i32,
            ((mats[index] >> 16) & 0xffff) as i32,
        );
        if (acc <= op1 && acc + opmin > op1) || (op2 != 0 && acc <= op2 && acc + opmin > op2) {
            return true;
        }
        index += 1;
        if sum_greater_limit(mats, acc - op1, index, opmin.min(op1)) {
            return true;
        }
        if op2 != 0 && sum_greater_limit(mats, acc - op2, index, opmin.min(op2)) {
            return true;
        }
    }
    false
}

/// `field::check_with_sum_limit_m`.
fn sum_limit_m(
    mats: &[u32],
    acc: i32,
    index: usize,
    min: i32,
    max: i32,
    must_count: usize,
    should_continue: &mut bool,
) -> bool {
    if acc == 0 {
        return index == must_count && 0 >= min && 0 <= max;
    }
    if index == must_count {
        return sum_limit(mats, acc, index, 1, min, max, should_continue);
    }
    if index >= mats.len() {
        return false;
    }
    let (op1, op2) = (
        (mats[index] & 0xffff) as i32,
        ((mats[index] >> 16) & 0xffff) as i32,
    );
    if acc >= op1
        && sum_limit_m(
            mats,
            acc - op1,
            index + 1,
            min,
            max,
            must_count,
            should_continue,
        )
    {
        return true;
    }
    op2 != 0
        && acc >= op2
        && sum_limit_m(
            mats,
            acc - op2,
            index + 1,
            min,
            max,
            must_count,
            should_continue,
        )
}

/// `field::check_with_sum_greater_limit_m`; `track` says whether `should_continue` is wanted.
fn sum_greater_limit_m(
    mats: &[u32],
    acc: i32,
    index: usize,
    opmin: i32,
    must_count: usize,
    should_continue: &mut bool,
    track: bool,
) -> bool {
    if acc <= 0 {
        return index == must_count && acc + opmin > 0;
    }
    if index == must_count {
        return sum_greater_limit(mats, acc, index, opmin);
    }
    if index >= mats.len() {
        return false;
    }
    let (op1, op2) = (
        (mats[index] & 0xffff) as i32,
        ((mats[index] >> 16) & 0xffff) as i32,
    );
    if sum_greater_limit_m(
        mats,
        acc - op1,
        index + 1,
        opmin.min(op1),
        must_count,
        should_continue,
        track,
    ) {
        return true;
    }
    if op2 != 0
        && sum_greater_limit_m(
            mats,
            acc - op2,
            index + 1,
            opmin.min(op2),
            must_count,
            should_continue,
            track,
        )
    {
        return true;
    }
    if track && index < must_count && acc - op1 <= 0 && (op2 == 0 || acc - op2 <= 0) {
        *should_continue = false;
    }
    false
}

/// The must-select cards followed by the group's other cards, with their sum values (a 0 value
/// is an error). Upstream: the `cv` vector of the sum natives; `function_index` is the filter.
fn sum_cards(
    cx: &mut Cx<'_>,
    g: GroupId,
    function_index: i32,
    first_extra: i32,
    clear_must: bool,
) -> Result<(Vec<(CardId, u32)>, usize), ScriptError> {
    let must = duel(cx)?.must_select_cards();
    let mut cv = must.clone();
    for c in duel(cx)?.group_cards(g) {
        if !must.contains(&c) {
            cv.push(c);
        }
    }
    if clear_must {
        duel(cx)?.set_must_select_cards(Vec::new());
    }
    let mut out = Vec::new();
    for (c, v) in operation_values_for(cx, &cv, function_index, first_extra)? {
        let v = v as u32;
        if v == 0 {
            return Err(ScriptError::new(
                "Group contains a card for which the value function returned 0.",
            ));
        }
        out.push((c, v));
    }
    Ok((out, must.len()))
}

/// `Group:CheckWithSumEqual(f, sum, min, max, ...)`.
fn check_with_sum_equal(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(5)?;
    let acc = u32::from_lua(cx, 3)? as i32;
    let mut min = i32::from_lua(cx, 4)?;
    let mut max = i32::from_lua(cx, 5)?;
    if min < 0 {
        min = 0;
    }
    if max < min {
        max = min;
    }
    let (cards, mcount) = sum_cards(cx, g, 2, 6, true)?;
    let mats: Vec<u32> = cards.iter().map(|&(_, v)| v).collect();
    let mut should_continue = true;
    let ok = sum_limit_m(&mats, acc, 0, min, max, mcount, &mut should_continue);
    cx.push_boolean(ok);
    cx.push_boolean(should_continue);
    Ok(Flow::Return)
}

/// `Group:CheckWithSumGreater(f, sum, ...)`.
fn check_with_sum_greater(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let acc = u32::from_lua(cx, 3)? as i32;
    let (cards, mcount) = sum_cards(cx, g, 2, 4, true)?;
    let mats: Vec<u32> = cards.iter().map(|&(_, v)| v).collect();
    let mut should_continue = true;
    let ok = sum_greater_limit_m(&mats, acc, 0, 0xffff, mcount, &mut should_continue, true);
    cx.push_boolean(ok);
    cx.push_boolean(should_continue);
    Ok(Flow::Return)
}

fn select_sum_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (_, list) = duel(cx)?.return_cards();
    duel(cx)?.set_must_select_cards(Vec::new());
    let id = duel(cx)?.new_group(list);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group:SelectWithSumEqual(player, f, sum, min, max, ...)`.
fn select_with_sum_equal(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(6)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let acc = u32::from_lua(cx, 4)?;
    let mut min = i32::from_lua(cx, 5)?;
    let mut max = i32::from_lua(cx, 6)?;
    if min < 0 {
        min = 0;
    }
    if max < min {
        max = min;
    }
    let (cards, mcount) = sum_cards(cx, g, 3, 7, false)?;
    let mats: Vec<u32> = cards.iter().map(|&(_, v)| v).collect();
    let mut should_continue = true;
    if !sum_limit_m(&mats, acc as i32, 0, min, max, mcount, &mut should_continue) {
        duel(cx)?.set_must_select_cards(Vec::new());
        let id = duel(cx)?.new_group(Vec::new());
        push_group(cx, id)?;
        return Ok(Flow::Return);
    }
    duel(cx)?.start_select_sum(player, acc, min, max, cards, mcount);
    Ok(Flow::YieldThen(select_sum_done))
}

/// `Group:SelectWithSumGreater(player, f, sum, ...)`.
fn select_with_sum_greater(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(4)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let acc = u32::from_lua(cx, 4)?;
    let (cards, mcount) = sum_cards(cx, g, 3, 5, false)?;
    let mats: Vec<u32> = cards.iter().map(|&(_, v)| v).collect();
    let mut should_continue = true;
    if !sum_greater_limit_m(
        &mats,
        acc as i32,
        0,
        0xffff,
        mcount,
        &mut should_continue,
        false,
    ) {
        duel(cx)?.set_must_select_cards(Vec::new());
        let id = duel(cx)?.new_group(Vec::new());
        push_group(cx, id)?;
        return Ok(Flow::Return);
    }
    duel(cx)?.start_select_sum(player, acc, 0, 0, cards, mcount);
    Ok(Flow::YieldThen(select_sum_done))
}

/// `Group:SelectUnselect(group2, player[, finishable, cancelable, min, max])`.
fn select_unselect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let other = if cx.is_nil(2) {
        None
    } else {
        Some(GroupId::from_lua(cx, 2)?)
    };
    let player = u8::from_lua(cx, 3)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let select = duel(cx)?.group_cards(g);
    let unselect = match other {
        Some(o) => duel(cx)?.group_cards(o),
        None => Vec::new(),
    };
    if select.iter().any(|c| unselect.contains(c)) {
        return Ok(Flow::Return);
    }
    let opt_bool = |cx: &mut Cx<'_>, i: i32| -> Result<bool, ScriptError> {
        if cx.arg_count() >= i && !cx.is_nil(i) {
            bool::from_lua(cx, i)
        } else {
            Ok(false)
        }
    };
    let finishable = opt_bool(cx, 4)?;
    let cancelable = opt_bool(cx, 5)?;
    let mut min = Option::<u16>::from_lua(cx, 6)?.unwrap_or(1);
    let max = Option::<u16>::from_lua(cx, 7)?.unwrap_or(1);
    if min > max {
        min = max;
    }
    duel(cx)?.start_select_unselect(player, cancelable, min, max, finishable, select, unselect);
    Ok(Flow::YieldThen(select_unselect_done))
}

fn select_unselect_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (canceled, list) = duel(cx)?.return_cards();
    if canceled || list.is_empty() {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    push_card_or_nil(cx, list.first().copied())
}

/// The continuation of `Group:Select` and `Group:FilterSelect` (`push_return_cards`).
fn select_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (canceled, list) = duel(cx)?.return_cards();
    let cancelable = (cx.is_boolean(5) && bool::from_lua(cx, 5).unwrap_or(false))
        || (cx.is_boolean(6) && bool::from_lua(cx, 6).unwrap_or(false));
    if canceled && cancelable {
        cx.push_nil();
    } else {
        let id = duel(cx)?.new_group(if canceled { Vec::new() } else { list });
        push_group(cx, id)?;
    }
    Ok(Flow::Return)
}

/// `Group:Select(player, min, max[, cancelable], exception)`.
fn select(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(5)?;
    let (cancelable, lastarg) = if cx.is_boolean(5) {
        (bool::from_lua(cx, 5)?, 6)
    } else {
        (false, 5)
    };
    let cards = without_exception(cx, g, lastarg)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (min, max) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    duel(cx)?.start_select_cards(player, cancelable, min, max, cards);
    Ok(Flow::YieldThen(select_done))
}

/// `Group:FilterSelect(player, f, min, max[, cancelable], exception, ...)`.
fn filter_select(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(6)?;
    if !cx.is_function(3) {
        return Err(cx.param_error_for(3, "Function"));
    }
    let (cancelable, lastarg) = if cx.is_boolean(6) {
        (bool::from_lua(cx, 6)?, 7)
    } else {
        (false, 6)
    };
    let cards = without_exception(cx, g, lastarg)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (min, max) = (u16::from_lua(cx, 4)?, u16::from_lua(cx, 5)?);
    let found = matching_at(cx, 3, &cards, lastarg + 1, None)?;
    duel(cx)?.start_select_cards(player, cancelable, min, max, found);
    Ok(Flow::YieldThen(select_done))
}

/// `Group:RandomSelect(player, count)`.
fn random_select(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 2)?;
    let count = u32::from_lua(cx, 3)? as usize;
    let cards = duel(cx)?.group_cards(g);
    let picked = duel(cx)?.random_select(player, &cards, count);
    let id = duel(cx)?.new_group(picked);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group:GetSum(f, ...)`.
fn get_sum(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let sum = operation_values(cx, g)?
        .iter()
        .fold(0i64, |a, (_, v)| a.wrapping_add(*v));
    cx.push_integer(sum);
    Ok(Flow::Return)
}

/// `Group:GetBitwiseAnd(f, ...)`.
fn get_bitwise_and(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let total = operation_values(cx, g)?
        .iter()
        .fold(u64::MAX, |a, (_, v)| a & v.cast_unsigned());
    cx.push_integer(total.cast_signed());
    Ok(Flow::Return)
}

/// `Group:GetBitwiseOr(f, ...)`.
fn get_bitwise_or(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let total = operation_values(cx, g)?
        .iter()
        .fold(0u64, |a, (_, v)| a | v.cast_unsigned());
    cx.push_integer(total.cast_signed());
    Ok(Flow::Return)
}

/// The cards holding the extreme value, and that value. `better(new, best)` says whether a new
/// value replaces the best.
fn extreme_group(cx: &mut Cx<'_>, better: fn(i64, i64) -> bool) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let values = operation_values(cx, g)?;
    let Some(&(_, mut best)) = values.first() else {
        return Ok(Flow::Return);
    };
    let mut cards = Vec::new();
    for (c, v) in values {
        if v == best {
            cards.push(c);
        } else if better(v, best) {
            cards = vec![c];
            best = v;
        }
    }
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    cx.push_integer(best);
    Ok(Flow::Return)
}

/// `Group:GetMinGroup(f, ...)`.
fn get_min_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    extreme_group(cx, |new, best| new < best)
}

/// `Group:GetMaxGroup(f, ...)`.
fn get_max_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    extreme_group(cx, |new, best| new > best)
}

/// Which cards of `g` the exception argument at `idx` excludes, one flag per card in container
/// order. A single card is compared by identity; a group is walked in step with the container
/// exactly like upstream's `should_remove` / `should_keep`, so an exception card that is not in
/// `g` blocks every later exception.
fn exception_flags(cx: &mut Cx<'_>, cards: &[CardId], idx: i32) -> Result<Vec<bool>, ScriptError> {
    if cx.is_nil(idx) {
        return Ok(vec![false; cards.len()]);
    }
    Ok(match card_or_group(cx, idx)? {
        CardOrGroup::Card(ex) => cards.iter().map(|&c| c == ex).collect(),
        CardOrGroup::Group(eg) => {
            let ex = duel(cx)?.group_cards(eg);
            let mut next = 0;
            cards
                .iter()
                .map(|&c| {
                    if next < ex.len() && ex[next] == c {
                        next += 1;
                        true
                    } else {
                        false
                    }
                })
                .collect()
        }
    })
}

/// Calls the filter for one card; errors are logged and count as no match.
fn match_one(cx: &mut Cx<'_>, card: CardId, first_extra: i32) -> Result<bool, ScriptError> {
    let extra = (cx.arg_count() - first_extra + 1).max(0);
    let h = duel(cx)?.card_handle(card);
    match cx.check_matching(2, &h, first_extra, extra) {
        Ok(r) => Ok(r),
        Err(lines) => {
            for m in lines {
                duel(cx)?.log_from_script(&m);
            }
            Ok(false)
        }
    }
}

/// `Group:Match(f, exception, ...)`: keeps the matching cards in place (dropping the exceptions)
/// and returns the group.
fn match_in_place(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let cards = duel(cx)?.group_cards(g);
    let excepted = exception_flags(cx, &cards, 3)?;
    group(cx, g)?.iterator_dirty = true;
    let mut gone = Vec::new();
    for (&c, ex) in cards.iter().zip(excepted) {
        if ex || !match_one(cx, c, 4)? {
            gone.push(c);
        }
    }
    group(cx, g)?.container.retain(|c| !gone.contains(c));
    push_self(cx, g)
}

/// `Group:Remove(f, exception, ...)`: removes the matching cards, except the exceptions, in place.
fn remove_matching(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let cards = duel(cx)?.group_cards(g);
    let excepted = exception_flags(cx, &cards, 3)?;
    group(cx, g)?.iterator_dirty = true;
    let mut gone = Vec::new();
    for (&c, ex) in cards.iter().zip(excepted) {
        if !ex && match_one(cx, c, 4)? {
            gone.push(c);
        }
    }
    group(cx, g)?.container.retain(|c| !gone.contains(c));
    push_self(cx, g)
}

/// `Group:Split(f, exception, ...)`: the matching cards, and everything else. Every exception
/// card goes to the second group, whether or not it was in this group.
fn split(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let exceptions = if cx.is_nil(3) {
        Vec::new()
    } else {
        cards_of_arg(cx, 3)?
    };
    let cards = without_exception(cx, g, 3)?;
    let yes = matching(cx, &cards, 4, None)?;
    let mut no: Vec<CardId> = cards.into_iter().filter(|c| !yes.contains(c)).collect();
    no.extend(exceptions);
    let (a, b) = (duel(cx)?.new_group(yes), duel(cx)?.new_group(no));
    push_group(cx, a)?;
    push_group(cx, b)?;
    Ok(Flow::Return)
}

/// `Group:SearchCard(f, ...)`: the first matching card, or nothing.
fn search_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let cards = duel(cx)?.group_cards(g);
    if let Some(&c) = matching(cx, &cards, 3, Some(1))?.first() {
        let h = duel(cx)?.card_handle(c);
        cx.push_object(&h);
    }
    Ok(Flow::Return)
}

/// `Group:Clear()`: empties the group in place and returns it.
fn clear(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    let data = group(cx, g)?;
    data.iterator_dirty = true;
    data.container.clear();
    push_self(cx, g)
}

/// `Group:Includes(other)`: whether every card of `other` is in this group.
fn includes(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let other = GroupId::from_lua(cx, 2)?;
    let duel = duel(cx)?;
    let (mine, theirs) = (duel.group_slice(g), duel.group_slice(other));
    let all = theirs.iter().all(|c| mine.contains(c));
    cx.push_boolean(all);
    Ok(Flow::Return)
}

/// `Group:AddCard(card_or_group)` / `Group:Merge`: adds in place and returns the group.
fn add_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let arg = card_or_group(cx, 2)?;
    let cards = cards_of(cx, &arg)?;
    let data = group(cx, g)?;
    data.iterator_dirty = true;
    for c in cards {
        data.insert(c);
    }
    push_self(cx, g)
}

/// `Group:RemoveCard(card_or_group)` / `Group:Sub`: removes in place and returns the group.
fn remove_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let arg = card_or_group(cx, 2)?;
    if matches!(arg, CardOrGroup::Group(other) if other == g) {
        group(cx, g)?.iterator_dirty = true;
        return Err(ScriptError::new("Attempting to remove a group from itself"));
    }
    let cards = cards_of(cx, &arg)?;
    let data = group(cx, g)?;
    data.iterator_dirty = true;
    for c in cards {
        data.remove(c);
    }
    push_self(cx, g)
}

/// `Group:GetFirst()`: starts the iteration.
fn get_first(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    let data = group(cx, g)?;
    data.iterator_dirty = false;
    data.iterator = 0;
    let first = data.container.first().copied();
    push_card_or_nil(cx, first)
}

/// `Group:GetNext()`: the next card of the iteration, or nil at the end.
fn get_next(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    let data = group(cx, g)?;
    if data.iterator_dirty {
        return Err(ScriptError::new(
            "Called Group.GetNext without first calling Group.GetFirst",
        ));
    }
    let next = if data.iterator >= data.container.len() {
        None
    } else {
        data.iterator += 1;
        data.container.get(data.iterator).copied()
    };
    push_card_or_nil(cx, next)
}

fn push_card_or_nil(cx: &mut Cx<'_>, card: Option<CardId>) -> Result<Flow, ScriptError> {
    match card {
        Some(c) => {
            let h = duel(cx)?.card_handle(c);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// `Group:TakeatPos(pos)`: the card at a 0-based position, or nil.
fn take_at_pos(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let pos = u64::from_lua(cx, 2)?;
    let card = usize::try_from(pos)
        .ok()
        .and_then(|p| group(cx, g).ok()?.container.get(p).copied());
    push_card_or_nil(cx, card)
}

/// `Group:IsContains(card)`.
fn is_contains(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let c = CardId::from_lua(cx, 2)?;
    let has = group(cx, g)?.has(c);
    cx.push_boolean(has);
    Ok(Flow::Return)
}

/// `Group:Equal(other)`: same cards. `__eq`, `__lt` and `__le` compare sizes only, as upstream.
fn compare(cx: &mut Cx<'_>, how: fn(&GroupData, &GroupData) -> bool) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let other = GroupId::from_lua(cx, 2)?;
    let (a, b) = (group(cx, g)?.clone(), group(cx, other)?.clone());
    cx.push_boolean(how(&a, &b));
    Ok(Flow::Return)
}
fn equal(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    compare(cx, |a, b| a.container == b.container)
}
fn size_eq(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    compare(cx, |a, b| a.container.len() == b.container.len())
}
fn size_lt(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    compare(cx, |a, b| a.container.len() < b.container.len())
}
fn size_le(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    compare(cx, |a, b| a.container.len() <= b.container.len())
}

/// `Group.__sub` (`a - b`): a new group without the card or the group's cards.
fn sub_operator(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let g = GroupId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let arg = card_or_group(cx, 2)?;
    let removed = cards_of(cx, &arg)?;
    let mut cards = duel(cx)?.group_cards(g);
    cards.retain(|c| !removed.contains(c));
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `get_binary_op_group_card_parameters`: the group operand, and the other operand as a group or a card.
fn binary_operands(cx: &mut Cx<'_>) -> Result<(GroupId, CardOrGroup), ScriptError> {
    let obj = |cx: &Cx<'_>, i| match cx.object(i) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(kind, id)) => Ok(Some((kind, id))),
        _ => Ok(None),
    };
    let (Some(mut a), Some(mut b)) = (obj(cx, 1)?, obj(cx, 2)?) else {
        return Err(ScriptError::new(
            "At least 1 parameter should be \"Group\".",
        ));
    };
    if a.0 != ObjKind::Group {
        std::mem::swap(&mut a, &mut b);
    }
    if a.0 != ObjKind::Group {
        return Err(ScriptError::new(
            "At least 1 parameter should be \"Group\".",
        ));
    }
    match b.0 {
        ObjKind::Group => Ok((GroupId(a.1), CardOrGroup::Group(GroupId(b.1)))),
        ObjKind::Card => Ok((GroupId(a.1), CardOrGroup::Card(CardId(b.1)))),
        _ => Err(ScriptError::new(
            "A parameter isn't \"Group\" nor \"Card\".",
        )),
    }
}

/// `Group.__band` (`a & b`): the cards in both groups, or the card if the group has it.
fn band_operator(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let (g, other) = binary_operands(cx)?;
    let mut cards = duel(cx)?.group_cards(g);
    let keep = cards_of(cx, &other)?;
    cards.retain(|c| keep.contains(c));
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group.__add` (`a + b`): the union of the groups, or the group with the card added.
fn add_operator(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let (g, other) = binary_operands(cx)?;
    let mut cards = duel(cx)?.group_cards(g);
    cards.extend(cards_of(cx, &other)?);
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// Registers the `Group` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library("Group", &super::refs::GROUP);
    state.register_library(
        "Group",
        &[
            ("CreateGroup", create_group_lua),
            ("FromCards", create_group_lua),
            ("GetCount", get_count_lua),
            ("Clone", clone_lua),
            ("KeepAlive", keep_alive_lua),
            ("DeleteGroup", delete_group_lua),
            ("AddCard", add_card),
            ("Merge", add_card),
            ("RemoveCard", remove_card),
            ("Sub", remove_card),
            ("GetFirst", get_first),
            ("GetNext", get_next),
            ("TakeatPos", take_at_pos),
            ("IsContains", is_contains),
            ("Equal", equal),
            ("Filter", filter),
            ("FilterCount", filter_count),
            ("GetClassCount", get_class_count),
            ("GetClass", get_class),
            ("CheckWithSumEqual", check_with_sum_equal),
            ("CheckWithSumGreater", check_with_sum_greater),
            ("SelectUnselect", select_unselect),
            ("SelectWithSumEqual", select_with_sum_equal),
            ("SelectWithSumGreater", select_with_sum_greater),
            ("GetBinClassCount", get_bin_class_count),
            ("Select", select),
            ("FilterSelect", filter_select),
            ("RandomSelect", random_select),
            ("IsExists", is_exists),
            ("Clear", clear),
            ("GetSum", get_sum),
            ("GetBitwiseAnd", get_bitwise_and),
            ("GetBitwiseOr", get_bitwise_or),
            ("GetMinGroup", get_min_group),
            ("GetMaxGroup", get_max_group),
            ("Match", match_in_place),
            ("Remove", remove_matching),
            ("Split", split),
            ("SearchCard", search_card),
            ("Includes", includes),
            ("__len", get_count_lua),
            ("__eq", size_eq),
            ("__lt", size_lt),
            ("__le", size_le),
            ("__sub", sub_operator),
            ("__band", band_operator),
            ("__add", add_operator),
        ],
    );
}

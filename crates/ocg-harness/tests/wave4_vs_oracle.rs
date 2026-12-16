//! Differential scenarios of the "wave4" work: `core.summon_depth` (nested Normal Summon), natives no sweep reached, and the
//! PhaseEvent step-26 clearing. Each scenario must give the same messages in both cores.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card {
        team,
        code,
        location,
        sequence,
        position,
    }
}

#[test]
fn a_summon_inside_a_summon_procedure_operation_is_nested() {
    // `SummonRule` counts its nesting in `core.summon_depth` (step 0 raises it, steps 5/8/10 lower it): a Normal Summon started
    // by the operation of another Summon's procedure stops at step 8 (no placement, no summon count, no events) and is not
    // cancelable. Without the counter the inner Summon is fully carried out.
    run_with(
        &Scenario {
            name: "nested summon",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil)
    local m, n = g:GetFirst(), g:GetNext()
    local pe = Effect.CreateEffect(m)
    pe:SetType(EFFECT_TYPE_SINGLE) pe:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
    pe:SetCode(EFFECT_SUMMON_PROC) pe:SetValue(SUMMON_TYPE_TRIBUTE+0x100)
    pe:SetCondition(function(e, c) return c == nil or true end)
    pe:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c)
      Debug.Message('outer op', Duel.IsSummonCancelable(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
      Duel.Summon(tp, n, true, nil)
      Debug.Message('inner done', n:GetLocation(), Duel.IsSummonCancelable(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
    end)
    m:RegisterEffect(pe)
    Duel.Summon(tp, m, false, pe, 0, 0x7)
    Debug.Message('after', m:GetLocation(), n:GetLocation(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON), Duel.GetFlagEffect(tp, 1))
  end)
  c:RegisterEffect(e1)
end",
            cards: &[card(0, 0, 0x02, 0, 0x8), card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x02, 2, 0x8)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- natives no sweep game reached ----

const SPELL: Card = card(0, 0, 0x02, 0, 0x8);

fn spell_script(body: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
{body}
  end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    )
}

fn run_spell(name: &str, body: &str, cards: &[Card]) {
    run_with(
        &Scenario {
            name,
            script: spell_script(body),
            cards,
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn immune_effect_single_and_aura() {
    run_spell(
        "immune effect",
        "    Debug.Message('start')
    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local o = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    local mine = e
    local theirs = e:Clone() theirs:SetOwnerPlayer(1)
    local ei = Effect.CreateEffect(m)
    ei:SetType(EFFECT_TYPE_SINGLE)
    ei:SetCode(EFFECT_IMMUNE_EFFECT)
    ei:SetValue(function(e2, te) Debug.Message('immune value', te:GetOwnerPlayer(), e2:GetHandlerPlayer()) return te:GetOwnerPlayer() == 1 end)
    m:RegisterEffect(ei)
    Duel.Readjust()
    Debug.Message('single', m:IsImmuneToEffect(mine), m:IsImmuneToEffect(theirs), m:IsCanBeDisabledByEffect(mine), m:IsCanBeDisabledByEffect(theirs, false))
    local ea = Effect.CreateEffect(e:GetHandler())
    ea:SetType(EFFECT_TYPE_FIELD) ea:SetCode(EFFECT_IMMUNE_EFFECT)
    ea:SetTargetRange(0, LOCATION_MZONE)
    ea:SetValue(function(e2, te) return true end)
    Duel.RegisterEffect(ea, tp)
    Duel.Readjust()
    Debug.Message('aura', o:IsImmuneToEffect(mine), o:IsImmuneToEffect(theirs), o:IsCanBeDisabledByEffect(mine))
    Debug.Message('destroy', Duel.Destroy(o, REASON_EFFECT), Duel.Destroy(m, REASON_EFFECT), o:IsLocation(LOCATION_MZONE), m:IsLocation(LOCATION_MZONE))
    Debug.Message('again', m:IsImmuneToEffect(mine), m:IsImmuneToEffect(theirs), o:IsImmuneToEffect(mine))
    Debug.Message('counter', o:AddCounter(0x1, 1), m:AddCounter(0x1, 1))
    Debug.Message('release', Duel.Release(o, REASON_EFFECT), Duel.SendtoGrave(o, REASON_EFFECT))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
    );
}

#[test]
fn decrease_tribute_and_set_change_the_requirement() {
    // a level 7 monster needs two Tributes; EFFECT_DECREASE_TRIBUTE (plain: the largest wins, count-limited: each one subtracts)
    // and EFFECT_DECREASE_TRIBUTE_SET (the newest) lower what `GetTributeRequirement`, `IsSummonable` and `IsMSetable` see.
    run_spell(
        "decrease tribute",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil):GetFirst()
    local l = Effect.CreateEffect(m) l:SetType(EFFECT_TYPE_SINGLE) l:SetCode(EFFECT_CHANGE_LEVEL) l:SetValue(7) m:RegisterEffect(l)
    local function reg(code, v, count)
      local d = Effect.CreateEffect(m)
      d:SetType(EFFECT_TYPE_SINGLE) d:SetCode(code) d:SetValue(v)
      if count then d:SetProperty(EFFECT_FLAG_COUNT_LIMIT) d:SetCountLimit(count) end
      m:RegisterEffect(d)
    end
    Debug.Message('base', m:GetLevel(), m:GetTributeRequirement())
    reg(EFFECT_DECREASE_TRIBUTE, 0x10001)
    Debug.Message('plain', m:GetTributeRequirement(), m:IsSummonable(true, nil), m:IsMSetable(true, nil))
    reg(EFFECT_DECREASE_TRIBUTE, 0x20002, 1)
    Debug.Message('counted', m:GetTributeRequirement(), m:IsSummonable(true, nil))
    reg(EFFECT_DECREASE_TRIBUTE_SET, 0x10001)
    Debug.Message('set one', m:GetTributeRequirement(), m:IsMSetable(true, nil))
    reg(EFFECT_DECREASE_TRIBUTE_SET, 0x20002)
    Debug.Message('set two', m:GetTributeRequirement(), m:IsMSetable(true, nil))
    Debug.Message('done')",
        &[SPELL, card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x04, 0, 0x1), card(0, 1, 0x04, 1, 0x1)],
    );
}

#[test]
fn change_environment_names_the_field_spell() {
    // `Duel.GetEnvironment` / `Duel.IsEnvironment`: with no Field Spell the newest EFFECT_CHANGE_ENVIRONMENT field effect
    // (sorted by effect id) names the environment; the value is the code, the handler's player the owner.
    run_spell(
        "change environment",
        "    local function env(tag) Debug.Message(tag, Duel.GetEnvironment()) Debug.Message(tag .. '?', Duel.IsEnvironment(1234), Duel.IsEnvironment(5678, 0), Duel.IsEnvironment(5678, 1), Duel.IsEnvironment(5678, PLAYER_ALL, LOCATION_FZONE), Duel.IsEnvironment(5678, PLAYER_ALL, LOCATION_MZONE)) end
    env('none')
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_CHANGE_ENVIRONMENT) a:SetValue(1234)
    Duel.RegisterEffect(a, tp)
    env('one')
    local b = Effect.CreateEffect(e:GetHandler())
    b:SetType(EFFECT_TYPE_FIELD) b:SetCode(EFFECT_CHANGE_ENVIRONMENT) b:SetValue(5678)
    Duel.RegisterEffect(b, 1 - tp)
    env('two')
    a:Reset()
    env('reset')",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

#[test]
fn cannot_place_counter_blocks_players_and_cards() {
    // EFFECT_CANNOT_PLACE_COUNTER (player field effect, target function over the card, value = counter type):
    // `Card.IsCanAddCounter`, `Card.AddCounter`, `Duel.IsCanAddCounter` with and without card.
    run_spell(
        "cannot place counter",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local pe = Effect.CreateEffect(m)
    pe:SetType(EFFECT_TYPE_SINGLE) pe:SetCode(EFFECT_COUNTER_PERMIT+0x1) pe:SetValue(LOCATION_MZONE)
    m:RegisterEffect(pe)
    Debug.Message('before', m:IsCanAddCounter(0x1, 1), Duel.IsPlayerCanAddCounter and 0 or 1, Duel.IsCanAddCounter(tp, 0x1, 1, m), Duel.IsCanAddCounter(tp))
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_CANNOT_PLACE_COUNTER) a:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    a:SetTargetRange(1, 0)
    a:SetTarget(function(e2, c, tp2, ct) Debug.Message('target', c:GetCode(), tp2, ct) return ct == 0x2 end)
    Duel.RegisterEffect(a, tp)
    Debug.Message('some', m:IsCanAddCounter(0x1, 1), m:IsCanAddCounter(0x2, 1), Duel.IsCanAddCounter(tp, 0x1, 1, m), Duel.IsCanAddCounter(tp, 0x2, 1, m), Duel.IsCanAddCounter(tp), Duel.IsCanAddCounter(1 - tp))
    Debug.Message('add', m:AddCounter(0x1, 1), m:GetCounter(0x1), m:AddCounter(0x2, 1), m:GetCounter(0x2))
    local b = Effect.CreateEffect(e:GetHandler())
    b:SetType(EFFECT_TYPE_FIELD) b:SetCode(EFFECT_CANNOT_PLACE_COUNTER) b:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    b:SetTargetRange(1, 0)
    Duel.RegisterEffect(b, tp)
    Debug.Message('all', m:IsCanAddCounter(0x1, 1), Duel.IsCanAddCounter(tp), m:AddCounter(0x1, 1), m:GetCounter(0x1))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

/// Link Spider: Link-1, marker below.
const LINK_SPIDER: u32 = 98978921;

#[test]
fn link_rating_and_markers_follow_their_effects() {
    // `card::get_link` (UPDATE_LINK single/aura, CHANGE_LINK, CHANGE_LINK_FINAL, floor of 1) and `card::get_link_marker`
    // (ADD / REMOVE / CHANGE_LINKMARKER, rotated in defense position): the port printed the data values and ignored every effect.
    run_spell(
        "link effects",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):Filter(Card.IsCode, nil, 98978921):GetFirst()
    local function reg(code, v, single_range)
      local d = Effect.CreateEffect(m)
      d:SetType(EFFECT_TYPE_SINGLE) d:SetCode(code) d:SetValue(v)
      m:RegisterEffect(d)
      return d
    end
    local function show(tag)
      Debug.Message(tag, m:GetLink(), m:IsLink(1), m:IsLink(3, 4), m:IsLinkBelow(2), m:IsLinkAbove(3), m:GetLinkMarker(), m:IsLinkMarker(LINK_MARKER_TOP), m:IsLinkMarker(LINK_MARKER_BOTTOM), m:GetLinkedZone(), m:GetLinkedGroupCount())
    end
    show('base')
    local u = reg(EFFECT_UPDATE_LINK, 2)
    show('update')
    local c = reg(EFFECT_CHANGE_LINK, 4)
    show('change')
    local f = reg(EFFECT_CHANGE_LINK_FINAL, -3)
    show('final')
    u:Reset() c:Reset() f:Reset()
    local a = reg(EFFECT_ADD_LINKMARKER, LINK_MARKER_TOP+LINK_MARKER_LEFT)
    show('add')
    local r = reg(EFFECT_REMOVE_LINKMARKER, LINK_MARKER_BOTTOM)
    show('remove')
    Duel.ChangePosition(m, POS_FACEUP_DEFENSE)
    show('defense')
    local h = reg(EFFECT_CHANGE_LINKMARKER, LINK_MARKER_RIGHT)
    show('change marker')
    local au = Effect.CreateEffect(e:GetHandler())
    au:SetType(EFFECT_TYPE_FIELD) au:SetCode(EFFECT_UPDATE_LINK) au:SetTargetRange(LOCATION_MZONE, 0) au:SetValue(1)
    Duel.RegisterEffect(au, tp)
    show('aura')",
        &[SPELL, card(0, LINK_SPIDER, 0x04, 1, 0x1), card(0, 1, 0x04, 0, 0x1), card(0, 1, 0x04, 2, 0x1)],
    );
}

// ---- PhaseEvent step 26 ----

fn phase_script(raise_on: u32) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local n = 0
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_ADJUST)
  e1:SetOperation(function(e, tp)
    n = n + 1
    Debug.Message('adjust', n, Duel.GetCurrentPhase(), Duel.GetCurrentChain())
    if n == {raise_on} then Duel.RaiseEvent(e:GetHandler(), EVENT_CUSTOM+7, e, 0, 0, 0, 0) end
  end)
  Duel.RegisterEffect(e1, 0)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_CUSTOM+7)
  e2:SetOperation(function(e) Debug.Message('custom fired', Duel.GetCurrentPhase()) end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e) Debug.Message('main1 check', Duel.CheckEvent(EVENT_CUSTOM+7)) end)
  Duel.RegisterEffect(e3, 0)
end"
        )
        .into_boxed_str(),
    )
}

#[test]
fn phase_event_step_26_discards_the_events_still_pending_when_a_phase_ends() {
    // step 26 of `PhaseEvent` clears `instant_event`, `point_event`, `full_event`, `delayed_activate_event` and `quick_f_chain`.
    // An event raised by the `EVENT_ADJUST` pass at the end of the draw / standby phase (the 1st..3rd adjust of the duel) has run
    // its continuous effect, but stays in `instant_event`: the oracle reports `Duel.CheckEvent` false at the start of the Main
    // Phase, a port that leaves the lists alone reports true (and a later window fires the event again).
    for raise_on in 1..=3 {
        run(&Scenario {
            name: "phase event step 26",
            script: phase_script(raise_on),
            cards: &[
                card(0, 0, 0x01, 0, 0x8),
                card(0, 1, 0x01, 1, 0x8),
                card(1, 1, 0x01, 0, 0x8),
            ],
            responses: &[
                resp(7),
                vec![0xfe],
                resp(7),
                vec![0xfe],
                resp(7),
                vec![0xfe],
            ],
            expect: &[],
            activations: None,
            draws: (0, 1),
        });
    }
}

#[test]
fn darkness_hide_sets_the_hidden_flag_of_the_query() {
    // `card::get_infos`: `QUERY_IS_HIDDEN` is `is_affected_by_effect(EFFECT_DARKNESS_HIDE)` (the port always wrote 0). The location
    // queries the harness compares at every prompt carry it.
    run_spell(
        "darkness hide",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local h = Effect.CreateEffect(m)
    h:SetType(EFFECT_TYPE_SINGLE) h:SetCode(EFFECT_DARKNESS_HIDE)
    m:RegisterEffect(h)
    local au = Effect.CreateEffect(e:GetHandler())
    au:SetType(EFFECT_TYPE_FIELD) au:SetCode(EFFECT_DARKNESS_HIDE) au:SetTargetRange(0, LOCATION_MZONE)
    Duel.RegisterEffect(au, tp)
    Duel.Draw(tp, 1, REASON_EFFECT)",
        &[SPELL, card(0, 1, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1), card(0, 1, 0x01, 0, 0x8)],
    );
}

#[test]
fn oppo_chooses_spsummon_zone_hands_the_zone_prompt_over() {
    // `MoveToField` step 0: every available player `EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE` effect (whose operation, called with
    // (e, card, player, reason), accepts) passes the `MSG_SELECT_PLACE` to the other player and spends one use.
    run_with(
        &Scenario {
            name: "oppo chooses zone",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE) a:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    a:SetTargetRange(1, 0) a:SetCountLimit(1)
    a:SetOperation(function(e2, c, p, r) Debug.Message('oppo op', c:GetCode(), p, r) return true end)
    Duel.RegisterEffect(a, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil)
    Debug.Message('summon', Duel.SpecialSummon(g:GetFirst(), 0, tp, tp, false, false, POS_FACEUP))
    Debug.Message('summon again', Duel.SpecialSummon(g:GetNext(), 0, tp, tp, false, false, POS_FACEUP))
  end)
  c:RegisterEffect(e1)
end",
            cards: &[SPELL, card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x02, 2, 0x8)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 1], resp(1)],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

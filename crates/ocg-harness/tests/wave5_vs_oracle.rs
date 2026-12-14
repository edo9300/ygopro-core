//! Differential scenarios of the "wave5" work: items that earlier waves refused with an assert or a script error.
//! Each scenario must give the same messages in both cores.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
}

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

fn run_spell_flags(name: &str, body: &str, cards: &[Card], flags: u64) {
    run_full(&Scenario { name, script: spell_script(body), cards, responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)], expect: &[0x0b], activations: Some(1), draws: (0, 0) }, true, None, flags);
}

fn run_spell(name: &str, body: &str, cards: &[Card]) {
    run_spell_flags(name, body, cards, 0x100_0000);
}

#[test]
fn become_linked_zone_adds_its_value_to_the_linked_zone() {
    // `field::get_linked_zone` (not `actually_linked`): every EFFECT_BECOME_LINKED_ZONE value adds its player's half (low 7 bits
    // for player 0, bits 16.. for player 1). `Duel.GetLinkedZone` / `GetFreeLinkedZone` read it.
    run_spell(
        "become linked zone",
        "    Debug.Message('before', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_BECOME_LINKED_ZONE) a:SetValue(0x00430005)
    Duel.RegisterEffect(a, tp)
    Debug.Message('one', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp), Duel.GetFreeLinkedZone(tp))
    local b = Effect.CreateEffect(e:GetHandler())
    b:SetType(EFFECT_TYPE_FIELD) b:SetCode(EFFECT_BECOME_LINKED_ZONE) b:SetValue(function(e) Debug.Message('value fn') return 0x0008 end)
    Duel.RegisterEffect(b, 1 - tp)
    Debug.Message('two', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))
    a:Reset()
    Debug.Message('reset', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

#[test]
fn readjust_after_the_third_call_sends_the_handler_to_the_grave() {
    // `Duel.Readjust` counts its calls per handler in `core.readjust_map`; the fourth one sends the handler to the
    // Graveyard (`REASON_RULE`, no reason effect) and yields until that move is done.
    run_spell(
        "readjust fourth",
        "    local h = e:GetHandler()
    for i = 1, 5 do
      Debug.Message('call', i, h:GetLocation(), h:GetReason())
      Duel.Readjust()
    end
    Debug.Message('after', h:GetLocation(), h:GetReason(), h:GetReasonEffect() == nil, h:GetPreviousLocation())",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

//! Prints every generated constant as `NAME VALUE`, for tools/check_constants.sh.
use ocgcore::types::constants as c;

fn main() {
    println!("LOCATION_DECK {}", c::LOCATION_DECK);
    println!("LOCATION_HAND {}", c::LOCATION_HAND);
    println!("LOCATION_MZONE {}", c::LOCATION_MZONE);
    println!("LOCATION_SZONE {}", c::LOCATION_SZONE);
    println!("LOCATION_GRAVE {}", c::LOCATION_GRAVE);
    println!("LOCATION_REMOVED {}", c::LOCATION_REMOVED);
    println!("LOCATION_EXTRA {}", c::LOCATION_EXTRA);
    println!("LOCATION_OVERLAY {}", c::LOCATION_OVERLAY);
    println!("LOCATION_ONFIELD {}", c::LOCATION_ONFIELD);
    println!("POS_FACEUP_ATTACK {}", c::POS_FACEUP_ATTACK);
    println!("POS_FACEDOWN_ATTACK {}", c::POS_FACEDOWN_ATTACK);
    println!("POS_FACEUP_DEFENSE {}", c::POS_FACEUP_DEFENSE);
    println!("POS_FACEDOWN_DEFENSE {}", c::POS_FACEDOWN_DEFENSE);
    println!("POS_FACEUP {}", c::POS_FACEUP);
    println!("POS_FACEDOWN {}", c::POS_FACEDOWN);
    println!("POS_ATTACK {}", c::POS_ATTACK);
    println!("POS_DEFENSE {}", c::POS_DEFENSE);
    println!("TYPE_MONSTER {}", c::TYPE_MONSTER);
    println!("TYPE_SPELL {}", c::TYPE_SPELL);
    println!("TYPE_TRAP {}", c::TYPE_TRAP);
    println!("TYPE_NORMAL {}", c::TYPE_NORMAL);
    println!("TYPE_EFFECT {}", c::TYPE_EFFECT);
    println!("TYPE_FUSION {}", c::TYPE_FUSION);
    println!("TYPE_RITUAL {}", c::TYPE_RITUAL);
    println!("TYPE_TRAPMONSTER {}", c::TYPE_TRAPMONSTER);
    println!("TYPE_SPIRIT {}", c::TYPE_SPIRIT);
    println!("TYPE_UNION {}", c::TYPE_UNION);
    println!("TYPE_GEMINI {}", c::TYPE_GEMINI);
    println!("TYPE_TUNER {}", c::TYPE_TUNER);
    println!("TYPE_SYNCHRO {}", c::TYPE_SYNCHRO);
    println!("TYPE_TOKEN {}", c::TYPE_TOKEN);
    println!("TYPE_MAXIMUM {}", c::TYPE_MAXIMUM);
    println!("TYPE_QUICKPLAY {}", c::TYPE_QUICKPLAY);
    println!("TYPE_CONTINUOUS {}", c::TYPE_CONTINUOUS);
    println!("TYPE_EQUIP {}", c::TYPE_EQUIP);
    println!("TYPE_FIELD {}", c::TYPE_FIELD);
    println!("TYPE_COUNTER {}", c::TYPE_COUNTER);
    println!("TYPE_FLIP {}", c::TYPE_FLIP);
    println!("TYPE_TOON {}", c::TYPE_TOON);
    println!("TYPE_XYZ {}", c::TYPE_XYZ);
    println!("TYPE_PENDULUM {}", c::TYPE_PENDULUM);
    println!("TYPE_SPSUMMON {}", c::TYPE_SPSUMMON);
    println!("TYPE_LINK {}", c::TYPE_LINK);
    println!("ATTRIBUTE_EARTH {}", c::ATTRIBUTE_EARTH);
    println!("ATTRIBUTE_WATER {}", c::ATTRIBUTE_WATER);
    println!("ATTRIBUTE_FIRE {}", c::ATTRIBUTE_FIRE);
    println!("ATTRIBUTE_WIND {}", c::ATTRIBUTE_WIND);
    println!("ATTRIBUTE_LIGHT {}", c::ATTRIBUTE_LIGHT);
    println!("ATTRIBUTE_DARK {}", c::ATTRIBUTE_DARK);
    println!("ATTRIBUTE_DIVINE {}", c::ATTRIBUTE_DIVINE);
    println!("ATTRIBUTE_ALL {}", c::ATTRIBUTE_ALL);
    println!("RACE_WARRIOR {}", c::RACE_WARRIOR);
    println!("RACE_SPELLCASTER {}", c::RACE_SPELLCASTER);
    println!("RACE_FAIRY {}", c::RACE_FAIRY);
    println!("RACE_FIEND {}", c::RACE_FIEND);
    println!("RACE_ZOMBIE {}", c::RACE_ZOMBIE);
    println!("RACE_MACHINE {}", c::RACE_MACHINE);
    println!("RACE_AQUA {}", c::RACE_AQUA);
    println!("RACE_PYRO {}", c::RACE_PYRO);
    println!("RACE_ROCK {}", c::RACE_ROCK);
    println!("RACE_WINGEDBEAST {}", c::RACE_WINGEDBEAST);
    println!("RACE_PLANT {}", c::RACE_PLANT);
    println!("RACE_INSECT {}", c::RACE_INSECT);
    println!("RACE_THUNDER {}", c::RACE_THUNDER);
    println!("RACE_DRAGON {}", c::RACE_DRAGON);
    println!("RACE_BEAST {}", c::RACE_BEAST);
    println!("RACE_BEASTWARRIOR {}", c::RACE_BEASTWARRIOR);
    println!("RACE_DINOSAUR {}", c::RACE_DINOSAUR);
    println!("RACE_FISH {}", c::RACE_FISH);
    println!("RACE_SEASERPENT {}", c::RACE_SEASERPENT);
    println!("RACE_REPTILE {}", c::RACE_REPTILE);
    println!("RACE_PSYCHIC {}", c::RACE_PSYCHIC);
    println!("RACE_DIVINE {}", c::RACE_DIVINE);
    println!("RACE_CREATORGOD {}", c::RACE_CREATORGOD);
    println!("RACE_WYRM {}", c::RACE_WYRM);
    println!("RACE_CYBERSE {}", c::RACE_CYBERSE);
    println!("RACE_ILLUSION {}", c::RACE_ILLUSION);
    println!("RACE_CYBORG {}", c::RACE_CYBORG);
    println!("RACE_MAGICALKNIGHT {}", c::RACE_MAGICALKNIGHT);
    println!("RACE_HIGHDRAGON {}", c::RACE_HIGHDRAGON);
    println!("RACE_OMEGAPSYCHIC {}", c::RACE_OMEGAPSYCHIC);
    println!("RACE_CELESTIALWARRIOR {}", c::RACE_CELESTIALWARRIOR);
    println!("RACE_GALAXY {}", c::RACE_GALAXY);
    println!("RACE_YOKAI {}", c::RACE_YOKAI);
    println!("RACE_MAX {}", c::RACE_MAX);
    println!("RACE_ALL {}", c::RACE_ALL);
    println!("REASON_DESTROY {}", c::REASON_DESTROY);
    println!("REASON_RELEASE {}", c::REASON_RELEASE);
    println!("REASON_TEMPORARY {}", c::REASON_TEMPORARY);
    println!("REASON_MATERIAL {}", c::REASON_MATERIAL);
    println!("REASON_SUMMON {}", c::REASON_SUMMON);
    println!("REASON_BATTLE {}", c::REASON_BATTLE);
    println!("REASON_EFFECT {}", c::REASON_EFFECT);
    println!("REASON_COST {}", c::REASON_COST);
    println!("REASON_ADJUST {}", c::REASON_ADJUST);
    println!("REASON_LOST_TARGET {}", c::REASON_LOST_TARGET);
    println!("REASON_RULE {}", c::REASON_RULE);
    println!("REASON_SPSUMMON {}", c::REASON_SPSUMMON);
    println!("REASON_DISSUMMON {}", c::REASON_DISSUMMON);
    println!("REASON_FLIP {}", c::REASON_FLIP);
    println!("REASON_DISCARD {}", c::REASON_DISCARD);
    println!("REASON_RDAMAGE {}", c::REASON_RDAMAGE);
    println!("REASON_RRECOVER {}", c::REASON_RRECOVER);
    println!("REASON_RETURN {}", c::REASON_RETURN);
    println!("REASON_FUSION {}", c::REASON_FUSION);
    println!("REASON_SYNCHRO {}", c::REASON_SYNCHRO);
    println!("REASON_RITUAL {}", c::REASON_RITUAL);
    println!("REASON_XYZ {}", c::REASON_XYZ);
    println!("REASON_REPLACE {}", c::REASON_REPLACE);
    println!("REASON_DRAW {}", c::REASON_DRAW);
    println!("REASON_REDIRECT {}", c::REASON_REDIRECT);
    println!("REASON_LINK {}", c::REASON_LINK);
    println!("STATUS_DISABLED {}", c::STATUS_DISABLED);
    println!("STATUS_TO_ENABLE {}", c::STATUS_TO_ENABLE);
    println!("STATUS_TO_DISABLE {}", c::STATUS_TO_DISABLE);
    println!("STATUS_PROC_COMPLETE {}", c::STATUS_PROC_COMPLETE);
    println!("STATUS_SET_TURN {}", c::STATUS_SET_TURN);
    println!("STATUS_NO_LEVEL {}", c::STATUS_NO_LEVEL);
    println!("STATUS_BATTLE_RESULT {}", c::STATUS_BATTLE_RESULT);
    println!("STATUS_SPSUMMON_STEP {}", c::STATUS_SPSUMMON_STEP);
    println!("STATUS_FORM_CHANGED {}", c::STATUS_FORM_CHANGED);
    println!("STATUS_SUMMONING {}", c::STATUS_SUMMONING);
    println!("STATUS_EFFECT_ENABLED {}", c::STATUS_EFFECT_ENABLED);
    println!("STATUS_SUMMON_TURN {}", c::STATUS_SUMMON_TURN);
    println!("STATUS_DESTROY_CONFIRMED {}", c::STATUS_DESTROY_CONFIRMED);
    println!("STATUS_LEAVE_CONFIRMED {}", c::STATUS_LEAVE_CONFIRMED);
    println!("STATUS_BATTLE_DESTROYED {}", c::STATUS_BATTLE_DESTROYED);
    println!("STATUS_COPYING_EFFECT {}", c::STATUS_COPYING_EFFECT);
    println!("STATUS_CHAINING {}", c::STATUS_CHAINING);
    println!("STATUS_SUMMON_DISABLED {}", c::STATUS_SUMMON_DISABLED);
    println!("STATUS_ACTIVATE_DISABLED {}", c::STATUS_ACTIVATE_DISABLED);
    println!("STATUS_EFFECT_REPLACED {}", c::STATUS_EFFECT_REPLACED);
    println!("STATUS_FUTURE_FUSION {}", c::STATUS_FUTURE_FUSION);
    println!("STATUS_ATTACK_CANCELED {}", c::STATUS_ATTACK_CANCELED);
    println!("STATUS_INITIALIZING {}", c::STATUS_INITIALIZING);
    println!("STATUS_JUST_POS {}", c::STATUS_JUST_POS);
    println!("STATUS_CONTINUOUS_POS {}", c::STATUS_CONTINUOUS_POS);
    println!("STATUS_FORBIDDEN {}", c::STATUS_FORBIDDEN);
    println!("STATUS_ACT_FROM_HAND {}", c::STATUS_ACT_FROM_HAND);
    println!("STATUS_OPPO_BATTLE {}", c::STATUS_OPPO_BATTLE);
    println!("STATUS_FLIP_SUMMON_TURN {}", c::STATUS_FLIP_SUMMON_TURN);
    println!("STATUS_SPSUMMON_TURN {}", c::STATUS_SPSUMMON_TURN);
    println!("QUERY_CODE {}", c::QUERY_CODE);
    println!("QUERY_POSITION {}", c::QUERY_POSITION);
    println!("QUERY_ALIAS {}", c::QUERY_ALIAS);
    println!("QUERY_TYPE {}", c::QUERY_TYPE);
    println!("QUERY_LEVEL {}", c::QUERY_LEVEL);
    println!("QUERY_RANK {}", c::QUERY_RANK);
    println!("QUERY_ATTRIBUTE {}", c::QUERY_ATTRIBUTE);
    println!("QUERY_RACE {}", c::QUERY_RACE);
    println!("QUERY_ATTACK {}", c::QUERY_ATTACK);
    println!("QUERY_DEFENSE {}", c::QUERY_DEFENSE);
    println!("QUERY_BASE_ATTACK {}", c::QUERY_BASE_ATTACK);
    println!("QUERY_BASE_DEFENSE {}", c::QUERY_BASE_DEFENSE);
    println!("QUERY_REASON {}", c::QUERY_REASON);
    println!("QUERY_REASON_CARD {}", c::QUERY_REASON_CARD);
    println!("QUERY_EQUIP_CARD {}", c::QUERY_EQUIP_CARD);
    println!("QUERY_TARGET_CARD {}", c::QUERY_TARGET_CARD);
    println!("QUERY_OVERLAY_CARD {}", c::QUERY_OVERLAY_CARD);
    println!("QUERY_COUNTERS {}", c::QUERY_COUNTERS);
    println!("QUERY_OWNER {}", c::QUERY_OWNER);
    println!("QUERY_STATUS {}", c::QUERY_STATUS);
    println!("QUERY_IS_PUBLIC {}", c::QUERY_IS_PUBLIC);
    println!("QUERY_LSCALE {}", c::QUERY_LSCALE);
    println!("QUERY_RSCALE {}", c::QUERY_RSCALE);
    println!("QUERY_LINK {}", c::QUERY_LINK);
    println!("QUERY_IS_HIDDEN {}", c::QUERY_IS_HIDDEN);
    println!("QUERY_COVER {}", c::QUERY_COVER);
    println!("QUERY_END {}", c::QUERY_END);
    println!("LINK_MARKER_BOTTOM_LEFT {}", c::LINK_MARKER_BOTTOM_LEFT);
    println!("LINK_MARKER_BOTTOM {}", c::LINK_MARKER_BOTTOM);
    println!("LINK_MARKER_BOTTOM_RIGHT {}", c::LINK_MARKER_BOTTOM_RIGHT);
    println!("LINK_MARKER_LEFT {}", c::LINK_MARKER_LEFT);
    println!("LINK_MARKER_RIGHT {}", c::LINK_MARKER_RIGHT);
    println!("LINK_MARKER_TOP_LEFT {}", c::LINK_MARKER_TOP_LEFT);
    println!("LINK_MARKER_TOP {}", c::LINK_MARKER_TOP);
    println!("LINK_MARKER_TOP_RIGHT {}", c::LINK_MARKER_TOP_RIGHT);
    println!("MSG_RETRY {}", c::MSG_RETRY);
    println!("MSG_HINT {}", c::MSG_HINT);
    println!("MSG_WAITING {}", c::MSG_WAITING);
    println!("MSG_START {}", c::MSG_START);
    println!("MSG_WIN {}", c::MSG_WIN);
    println!("MSG_UPDATE_DATA {}", c::MSG_UPDATE_DATA);
    println!("MSG_UPDATE_CARD {}", c::MSG_UPDATE_CARD);
    println!("MSG_REQUEST_DECK {}", c::MSG_REQUEST_DECK);
    println!("MSG_SELECT_BATTLECMD {}", c::MSG_SELECT_BATTLECMD);
    println!("MSG_SELECT_IDLECMD {}", c::MSG_SELECT_IDLECMD);
    println!("MSG_SELECT_EFFECTYN {}", c::MSG_SELECT_EFFECTYN);
    println!("MSG_SELECT_YESNO {}", c::MSG_SELECT_YESNO);
    println!("MSG_SELECT_OPTION {}", c::MSG_SELECT_OPTION);
    println!("MSG_SELECT_CARD {}", c::MSG_SELECT_CARD);
    println!("MSG_SELECT_CHAIN {}", c::MSG_SELECT_CHAIN);
    println!("MSG_SELECT_PLACE {}", c::MSG_SELECT_PLACE);
    println!("MSG_SELECT_POSITION {}", c::MSG_SELECT_POSITION);
    println!("MSG_SELECT_TRIBUTE {}", c::MSG_SELECT_TRIBUTE);
    println!("MSG_SORT_CHAIN {}", c::MSG_SORT_CHAIN);
    println!("MSG_SELECT_COUNTER {}", c::MSG_SELECT_COUNTER);
    println!("MSG_SELECT_SUM {}", c::MSG_SELECT_SUM);
    println!("MSG_SELECT_DISFIELD {}", c::MSG_SELECT_DISFIELD);
    println!("MSG_SORT_CARD {}", c::MSG_SORT_CARD);
    println!("MSG_SELECT_UNSELECT_CARD {}", c::MSG_SELECT_UNSELECT_CARD);
    println!("MSG_CONFIRM_DECKTOP {}", c::MSG_CONFIRM_DECKTOP);
    println!("MSG_CONFIRM_CARDS {}", c::MSG_CONFIRM_CARDS);
    println!("MSG_SHUFFLE_DECK {}", c::MSG_SHUFFLE_DECK);
    println!("MSG_SHUFFLE_HAND {}", c::MSG_SHUFFLE_HAND);
    println!("MSG_REFRESH_DECK {}", c::MSG_REFRESH_DECK);
    println!("MSG_SWAP_GRAVE_DECK {}", c::MSG_SWAP_GRAVE_DECK);
    println!("MSG_SHUFFLE_SET_CARD {}", c::MSG_SHUFFLE_SET_CARD);
    println!("MSG_REVERSE_DECK {}", c::MSG_REVERSE_DECK);
    println!("MSG_DECK_TOP {}", c::MSG_DECK_TOP);
    println!("MSG_SHUFFLE_EXTRA {}", c::MSG_SHUFFLE_EXTRA);
    println!("MSG_NEW_TURN {}", c::MSG_NEW_TURN);
    println!("MSG_NEW_PHASE {}", c::MSG_NEW_PHASE);
    println!("MSG_CONFIRM_EXTRATOP {}", c::MSG_CONFIRM_EXTRATOP);
    println!("MSG_MOVE {}", c::MSG_MOVE);
    println!("MSG_POS_CHANGE {}", c::MSG_POS_CHANGE);
    println!("MSG_SET {}", c::MSG_SET);
    println!("MSG_SWAP {}", c::MSG_SWAP);
    println!("MSG_FIELD_DISABLED {}", c::MSG_FIELD_DISABLED);
    println!("MSG_SUMMONING {}", c::MSG_SUMMONING);
    println!("MSG_SUMMONED {}", c::MSG_SUMMONED);
    println!("MSG_SPSUMMONING {}", c::MSG_SPSUMMONING);
    println!("MSG_SPSUMMONED {}", c::MSG_SPSUMMONED);
    println!("MSG_FLIPSUMMONING {}", c::MSG_FLIPSUMMONING);
    println!("MSG_FLIPSUMMONED {}", c::MSG_FLIPSUMMONED);
    println!("MSG_CHAINING {}", c::MSG_CHAINING);
    println!("MSG_CHAINED {}", c::MSG_CHAINED);
    println!("MSG_CHAIN_SOLVING {}", c::MSG_CHAIN_SOLVING);
    println!("MSG_CHAIN_SOLVED {}", c::MSG_CHAIN_SOLVED);
    println!("MSG_CHAIN_END {}", c::MSG_CHAIN_END);
    println!("MSG_CHAIN_NEGATED {}", c::MSG_CHAIN_NEGATED);
    println!("MSG_CHAIN_DISABLED {}", c::MSG_CHAIN_DISABLED);
    println!("MSG_CARD_SELECTED {}", c::MSG_CARD_SELECTED);
    println!("MSG_RANDOM_SELECTED {}", c::MSG_RANDOM_SELECTED);
    println!("MSG_BECOME_TARGET {}", c::MSG_BECOME_TARGET);
    println!("MSG_DRAW {}", c::MSG_DRAW);
    println!("MSG_DAMAGE {}", c::MSG_DAMAGE);
    println!("MSG_RECOVER {}", c::MSG_RECOVER);
    println!("MSG_EQUIP {}", c::MSG_EQUIP);
    println!("MSG_LPUPDATE {}", c::MSG_LPUPDATE);
    println!("MSG_UNEQUIP {}", c::MSG_UNEQUIP);
    println!("MSG_CARD_TARGET {}", c::MSG_CARD_TARGET);
    println!("MSG_CANCEL_TARGET {}", c::MSG_CANCEL_TARGET);
    println!("MSG_PAY_LPCOST {}", c::MSG_PAY_LPCOST);
    println!("MSG_ADD_COUNTER {}", c::MSG_ADD_COUNTER);
    println!("MSG_REMOVE_COUNTER {}", c::MSG_REMOVE_COUNTER);
    println!("MSG_ATTACK {}", c::MSG_ATTACK);
    println!("MSG_BATTLE {}", c::MSG_BATTLE);
    println!("MSG_ATTACK_DISABLED {}", c::MSG_ATTACK_DISABLED);
    println!("MSG_DAMAGE_STEP_START {}", c::MSG_DAMAGE_STEP_START);
    println!("MSG_DAMAGE_STEP_END {}", c::MSG_DAMAGE_STEP_END);
    println!("MSG_MISSED_EFFECT {}", c::MSG_MISSED_EFFECT);
    println!("MSG_BE_CHAIN_TARGET {}", c::MSG_BE_CHAIN_TARGET);
    println!("MSG_CREATE_RELATION {}", c::MSG_CREATE_RELATION);
    println!("MSG_RELEASE_RELATION {}", c::MSG_RELEASE_RELATION);
    println!("MSG_TOSS_COIN {}", c::MSG_TOSS_COIN);
    println!("MSG_TOSS_DICE {}", c::MSG_TOSS_DICE);
    println!("MSG_ROCK_PAPER_SCISSORS {}", c::MSG_ROCK_PAPER_SCISSORS);
    println!("MSG_HAND_RES {}", c::MSG_HAND_RES);
    println!("MSG_ANNOUNCE_RACE {}", c::MSG_ANNOUNCE_RACE);
    println!("MSG_ANNOUNCE_ATTRIB {}", c::MSG_ANNOUNCE_ATTRIB);
    println!("MSG_ANNOUNCE_CARD {}", c::MSG_ANNOUNCE_CARD);
    println!("MSG_ANNOUNCE_NUMBER {}", c::MSG_ANNOUNCE_NUMBER);
    println!("MSG_CARD_HINT {}", c::MSG_CARD_HINT);
    println!("MSG_TAG_SWAP {}", c::MSG_TAG_SWAP);
    println!("MSG_RELOAD_FIELD {}", c::MSG_RELOAD_FIELD);
    println!("MSG_AI_NAME {}", c::MSG_AI_NAME);
    println!("MSG_SHOW_HINT {}", c::MSG_SHOW_HINT);
    println!("MSG_PLAYER_HINT {}", c::MSG_PLAYER_HINT);
    println!("MSG_MATCH_KILL {}", c::MSG_MATCH_KILL);
    println!("MSG_CUSTOM_MSG {}", c::MSG_CUSTOM_MSG);
    println!("MSG_REMOVE_CARDS {}", c::MSG_REMOVE_CARDS);
    println!("HINT_EVENT {}", c::HINT_EVENT);
    println!("HINT_MESSAGE {}", c::HINT_MESSAGE);
    println!("HINT_SELECTMSG {}", c::HINT_SELECTMSG);
    println!("HINT_OPSELECTED {}", c::HINT_OPSELECTED);
    println!("HINT_EFFECT {}", c::HINT_EFFECT);
    println!("HINT_RACE {}", c::HINT_RACE);
    println!("HINT_ATTRIB {}", c::HINT_ATTRIB);
    println!("HINT_CODE {}", c::HINT_CODE);
    println!("HINT_NUMBER {}", c::HINT_NUMBER);
    println!("HINT_CARD {}", c::HINT_CARD);
    println!("HINT_ZONE {}", c::HINT_ZONE);
    println!("CHINT_TURN {}", c::CHINT_TURN);
    println!("CHINT_CARD {}", c::CHINT_CARD);
    println!("CHINT_RACE {}", c::CHINT_RACE);
    println!("CHINT_ATTRIBUTE {}", c::CHINT_ATTRIBUTE);
    println!("CHINT_NUMBER {}", c::CHINT_NUMBER);
    println!("CHINT_DESC_ADD {}", c::CHINT_DESC_ADD);
    println!("CHINT_DESC_REMOVE {}", c::CHINT_DESC_REMOVE);
    println!("PHINT_DESC_ADD {}", c::PHINT_DESC_ADD);
    println!("PHINT_DESC_REMOVE {}", c::PHINT_DESC_REMOVE);
    println!("EFFECT_CLIENT_MODE_NORMAL {}", c::EFFECT_CLIENT_MODE_NORMAL);
    println!(
        "EFFECT_CLIENT_MODE_RESOLVE {}",
        c::EFFECT_CLIENT_MODE_RESOLVE
    );
    println!("EFFECT_CLIENT_MODE_RESET {}", c::EFFECT_CLIENT_MODE_RESET);
    println!("OPCODE_ADD {}", c::OPCODE_ADD);
    println!("OPCODE_SUB {}", c::OPCODE_SUB);
    println!("OPCODE_MUL {}", c::OPCODE_MUL);
    println!("OPCODE_DIV {}", c::OPCODE_DIV);
    println!("OPCODE_AND {}", c::OPCODE_AND);
    println!("OPCODE_OR {}", c::OPCODE_OR);
    println!("OPCODE_NEG {}", c::OPCODE_NEG);
    println!("OPCODE_NOT {}", c::OPCODE_NOT);
    println!("OPCODE_BAND {}", c::OPCODE_BAND);
    println!("OPCODE_BOR {}", c::OPCODE_BOR);
    println!("OPCODE_BNOT {}", c::OPCODE_BNOT);
    println!("OPCODE_BXOR {}", c::OPCODE_BXOR);
    println!("OPCODE_LSHIFT {}", c::OPCODE_LSHIFT);
    println!("OPCODE_RSHIFT {}", c::OPCODE_RSHIFT);
    println!("OPCODE_ALLOW_ALIASES {}", c::OPCODE_ALLOW_ALIASES);
    println!("OPCODE_ALLOW_TOKENS {}", c::OPCODE_ALLOW_TOKENS);
    println!("OPCODE_ISCODE {}", c::OPCODE_ISCODE);
    println!("OPCODE_ISSETCARD {}", c::OPCODE_ISSETCARD);
    println!("OPCODE_ISTYPE {}", c::OPCODE_ISTYPE);
    println!("OPCODE_ISRACE {}", c::OPCODE_ISRACE);
    println!("OPCODE_ISATTRIBUTE {}", c::OPCODE_ISATTRIBUTE);
    println!("OPCODE_GETCODE {}", c::OPCODE_GETCODE);
    println!("OPCODE_GETSETCARD {}", c::OPCODE_GETSETCARD);
    println!("OPCODE_GETTYPE {}", c::OPCODE_GETTYPE);
    println!("OPCODE_GETRACE {}", c::OPCODE_GETRACE);
    println!("OPCODE_GETATTRIBUTE {}", c::OPCODE_GETATTRIBUTE);
    println!("PLAYER_NONE {}", c::PLAYER_NONE);
    println!("PLAYER_ALL {}", c::PLAYER_ALL);
    println!("PHASE_DRAW {}", c::PHASE_DRAW);
    println!("PHASE_STANDBY {}", c::PHASE_STANDBY);
    println!("PHASE_MAIN1 {}", c::PHASE_MAIN1);
    println!("PHASE_BATTLE_START {}", c::PHASE_BATTLE_START);
    println!("PHASE_BATTLE_STEP {}", c::PHASE_BATTLE_STEP);
    println!("PHASE_DAMAGE {}", c::PHASE_DAMAGE);
    println!("PHASE_DAMAGE_CAL {}", c::PHASE_DAMAGE_CAL);
    println!("PHASE_BATTLE {}", c::PHASE_BATTLE);
    println!("PHASE_MAIN2 {}", c::PHASE_MAIN2);
    println!("PHASE_END {}", c::PHASE_END);
    println!("DUEL_TEST_MODE {}", c::DUEL_TEST_MODE);
    println!("DUEL_ATTACK_FIRST_TURN {}", c::DUEL_ATTACK_FIRST_TURN);
    println!(
        "DUEL_USE_TRAPS_IN_NEW_CHAIN {}",
        c::DUEL_USE_TRAPS_IN_NEW_CHAIN
    );
    println!("DUEL_6_STEP_BATLLE_STEP {}", c::DUEL_6_STEP_BATLLE_STEP);
    println!("DUEL_PSEUDO_SHUFFLE {}", c::DUEL_PSEUDO_SHUFFLE);
    println!(
        "DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE {}",
        c::DUEL_TRIGGER_WHEN_PRIVATE_KNOWLEDGE
    );
    println!("DUEL_SIMPLE_AI {}", c::DUEL_SIMPLE_AI);
    println!("DUEL_RELAY {}", c::DUEL_RELAY);
    println!(
        "DUEL_OCG_OBSOLETE_IGNITION {}",
        c::DUEL_OCG_OBSOLETE_IGNITION
    );
    println!("DUEL_1ST_TURN_DRAW {}", c::DUEL_1ST_TURN_DRAW);
    println!("DUEL_1_FACEUP_FIELD {}", c::DUEL_1_FACEUP_FIELD);
    println!("DUEL_PZONE {}", c::DUEL_PZONE);
    println!("DUEL_SEPARATE_PZONE {}", c::DUEL_SEPARATE_PZONE);
    println!("DUEL_EMZONE {}", c::DUEL_EMZONE);
    println!("DUEL_FSX_MMZONE {}", c::DUEL_FSX_MMZONE);
    println!(
        "DUEL_TRAP_MONSTERS_NOT_USE_ZONE {}",
        c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE
    );
    println!(
        "DUEL_RETURN_TO_DECK_TRIGGERS {}",
        c::DUEL_RETURN_TO_DECK_TRIGGERS
    );
    println!(
        "DUEL_TRIGGER_ONLY_IN_LOCATION {}",
        c::DUEL_TRIGGER_ONLY_IN_LOCATION
    );
    println!(
        "DUEL_SPSUMMON_ONCE_OLD_NEGATE {}",
        c::DUEL_SPSUMMON_ONCE_OLD_NEGATE
    );
    println!(
        "DUEL_CANNOT_SUMMON_OATH_OLD {}",
        c::DUEL_CANNOT_SUMMON_OATH_OLD
    );
    println!("DUEL_NO_STANDBY_PHASE {}", c::DUEL_NO_STANDBY_PHASE);
    println!("DUEL_NO_MAIN_PHASE_2 {}", c::DUEL_NO_MAIN_PHASE_2);
    println!("DUEL_3_COLUMNS_FIELD {}", c::DUEL_3_COLUMNS_FIELD);
    println!("DUEL_DRAW_UNTIL_5 {}", c::DUEL_DRAW_UNTIL_5);
    println!("DUEL_NO_HAND_LIMIT {}", c::DUEL_NO_HAND_LIMIT);
    println!("DUEL_UNLIMITED_SUMMONS {}", c::DUEL_UNLIMITED_SUMMONS);
    println!(
        "DUEL_INVERTED_QUICK_PRIORITY {}",
        c::DUEL_INVERTED_QUICK_PRIORITY
    );
    println!(
        "DUEL_EQUIP_NOT_SENT_IF_MISSING_TARGET {}",
        c::DUEL_EQUIP_NOT_SENT_IF_MISSING_TARGET
    );
    println!("DUEL_0_ATK_DESTROYED {}", c::DUEL_0_ATK_DESTROYED);
    println!("DUEL_STORE_ATTACK_REPLAYS {}", c::DUEL_STORE_ATTACK_REPLAYS);
    println!(
        "DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP {}",
        c::DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP
    );
    println!(
        "DUEL_CAN_REPOS_IF_NON_SUMPLAYER {}",
        c::DUEL_CAN_REPOS_IF_NON_SUMPLAYER
    );
    println!("DUEL_TCG_SEGOC_NONPUBLIC {}", c::DUEL_TCG_SEGOC_NONPUBLIC);
    println!(
        "DUEL_TCG_SEGOC_FIRSTTRIGGER {}",
        c::DUEL_TCG_SEGOC_FIRSTTRIGGER
    );
    println!(
        "DUEL_TCG_FAST_EFFECT_IGNITION {}",
        c::DUEL_TCG_FAST_EFFECT_IGNITION
    );
    println!("DUEL_EXTRA_DECK_RITUAL {}", c::DUEL_EXTRA_DECK_RITUAL);
    println!(
        "DUEL_NORMAL_SUMMON_FACEUP_DEF {}",
        c::DUEL_NORMAL_SUMMON_FACEUP_DEF
    );
    println!("DUEL_MODE_SPEED {}", c::DUEL_MODE_SPEED);
    println!("DUEL_MODE_RUSH {}", c::DUEL_MODE_RUSH);
    println!("DUEL_MODE_MR1 {}", c::DUEL_MODE_MR1);
    println!("DUEL_MODE_GOAT {}", c::DUEL_MODE_GOAT);
    println!("DUEL_MODE_MR2 {}", c::DUEL_MODE_MR2);
    println!("DUEL_MODE_MR3 {}", c::DUEL_MODE_MR3);
    println!("DUEL_MODE_MR4 {}", c::DUEL_MODE_MR4);
    println!("DUEL_MODE_MR5 {}", c::DUEL_MODE_MR5);
    println!("DUEL_MODE_MR1_FORB {}", c::DUEL_MODE_MR1_FORB);
    println!("DUEL_MODE_MR2_FORB {}", c::DUEL_MODE_MR2_FORB);
    println!("DUEL_MODE_MR3_FORB {}", c::DUEL_MODE_MR3_FORB);
    println!("DUEL_MODE_MR4_FORB {}", c::DUEL_MODE_MR4_FORB);
    println!("DUEL_MODE_MR5_FORB {}", c::DUEL_MODE_MR5_FORB);
    println!("EFFECT_STATUS_AVAILABLE {}", c::EFFECT_STATUS_AVAILABLE);
    println!("EFFECT_STATUS_SUMMON_SELF {}", c::EFFECT_STATUS_SUMMON_SELF);
    println!("EFFECT_COUNT_CODE_OATH {}", c::EFFECT_COUNT_CODE_OATH);
    println!("EFFECT_COUNT_CODE_DUEL {}", c::EFFECT_COUNT_CODE_DUEL);
    println!("EFFECT_COUNT_CODE_SINGLE {}", c::EFFECT_COUNT_CODE_SINGLE);
    println!("EFFECT_COUNT_CODE_CHAIN {}", c::EFFECT_COUNT_CODE_CHAIN);
    println!("RESET_SELF_TURN {}", c::RESET_SELF_TURN);
    println!("RESET_OPPO_TURN {}", c::RESET_OPPO_TURN);
    println!("RESET_PHASE {}", c::RESET_PHASE);
    println!("RESET_CHAIN {}", c::RESET_CHAIN);
    println!("RESET_EVENT {}", c::RESET_EVENT);
    println!("RESET_CARD {}", c::RESET_CARD);
    println!("RESET_CODE {}", c::RESET_CODE);
    println!("RESET_COPY {}", c::RESET_COPY);
    println!("RESET_DISABLE {}", c::RESET_DISABLE);
    println!("RESET_TURN_SET {}", c::RESET_TURN_SET);
    println!("RESET_TOGRAVE {}", c::RESET_TOGRAVE);
    println!("RESET_REMOVE {}", c::RESET_REMOVE);
    println!("RESET_TEMP_REMOVE {}", c::RESET_TEMP_REMOVE);
    println!("RESET_TOHAND {}", c::RESET_TOHAND);
    println!("RESET_TODECK {}", c::RESET_TODECK);
    println!("RESET_LEAVE {}", c::RESET_LEAVE);
    println!("RESET_TOFIELD {}", c::RESET_TOFIELD);
    println!("RESET_CONTROL {}", c::RESET_CONTROL);
    println!("RESET_OVERLAY {}", c::RESET_OVERLAY);
    println!("RESET_MSCHANGE {}", c::RESET_MSCHANGE);
    println!("EFFECT_TYPE_SINGLE {}", c::EFFECT_TYPE_SINGLE);
    println!("EFFECT_TYPE_FIELD {}", c::EFFECT_TYPE_FIELD);
    println!("EFFECT_TYPE_EQUIP {}", c::EFFECT_TYPE_EQUIP);
    println!("EFFECT_TYPE_ACTIONS {}", c::EFFECT_TYPE_ACTIONS);
    println!("EFFECT_TYPE_ACTIVATE {}", c::EFFECT_TYPE_ACTIVATE);
    println!("EFFECT_TYPE_FLIP {}", c::EFFECT_TYPE_FLIP);
    println!("EFFECT_TYPE_IGNITION {}", c::EFFECT_TYPE_IGNITION);
    println!("EFFECT_TYPE_TRIGGER_O {}", c::EFFECT_TYPE_TRIGGER_O);
    println!("EFFECT_TYPE_QUICK_O {}", c::EFFECT_TYPE_QUICK_O);
    println!("EFFECT_TYPE_TRIGGER_F {}", c::EFFECT_TYPE_TRIGGER_F);
    println!("EFFECT_TYPE_QUICK_F {}", c::EFFECT_TYPE_QUICK_F);
    println!("EFFECT_TYPE_CONTINUOUS {}", c::EFFECT_TYPE_CONTINUOUS);
    println!("EFFECT_TYPE_XMATERIAL {}", c::EFFECT_TYPE_XMATERIAL);
    println!("EFFECT_TYPE_GRANT {}", c::EFFECT_TYPE_GRANT);
    println!("EFFECT_TYPE_TARGET {}", c::EFFECT_TYPE_TARGET);
    println!("EFFECT_IMMUNE_EFFECT {}", c::EFFECT_IMMUNE_EFFECT);
    println!("EFFECT_DISABLE {}", c::EFFECT_DISABLE);
    println!("EFFECT_CANNOT_DISABLE {}", c::EFFECT_CANNOT_DISABLE);
    println!("EFFECT_SET_CONTROL {}", c::EFFECT_SET_CONTROL);
    println!(
        "EFFECT_CANNOT_CHANGE_CONTROL {}",
        c::EFFECT_CANNOT_CHANGE_CONTROL
    );
    println!("EFFECT_CANNOT_ACTIVATE {}", c::EFFECT_CANNOT_ACTIVATE);
    println!("EFFECT_CANNOT_TRIGGER {}", c::EFFECT_CANNOT_TRIGGER);
    println!("EFFECT_DISABLE_EFFECT {}", c::EFFECT_DISABLE_EFFECT);
    println!("EFFECT_DISABLE_CHAIN {}", c::EFFECT_DISABLE_CHAIN);
    println!(
        "EFFECT_DISABLE_TRAPMONSTER {}",
        c::EFFECT_DISABLE_TRAPMONSTER
    );
    println!("EFFECT_CANNOT_INACTIVATE {}", c::EFFECT_CANNOT_INACTIVATE);
    println!("EFFECT_CANNOT_DISEFFECT {}", c::EFFECT_CANNOT_DISEFFECT);
    println!(
        "EFFECT_CANNOT_CHANGE_POSITION {}",
        c::EFFECT_CANNOT_CHANGE_POSITION
    );
    println!("EFFECT_TRAP_ACT_IN_HAND {}", c::EFFECT_TRAP_ACT_IN_HAND);
    println!(
        "EFFECT_TRAP_ACT_IN_SET_TURN {}",
        c::EFFECT_TRAP_ACT_IN_SET_TURN
    );
    println!("EFFECT_REMAIN_FIELD {}", c::EFFECT_REMAIN_FIELD);
    println!("EFFECT_MONSTER_SSET {}", c::EFFECT_MONSTER_SSET);
    println!("EFFECT_QP_ACT_IN_SET_TURN {}", c::EFFECT_QP_ACT_IN_SET_TURN);
    println!("EFFECT_CANNOT_SUMMON {}", c::EFFECT_CANNOT_SUMMON);
    println!("EFFECT_CANNOT_FLIP_SUMMON {}", c::EFFECT_CANNOT_FLIP_SUMMON);
    println!(
        "EFFECT_CANNOT_SPECIAL_SUMMON {}",
        c::EFFECT_CANNOT_SPECIAL_SUMMON
    );
    println!("EFFECT_CANNOT_MSET {}", c::EFFECT_CANNOT_MSET);
    println!("EFFECT_CANNOT_SSET {}", c::EFFECT_CANNOT_SSET);
    println!("EFFECT_CANNOT_DRAW {}", c::EFFECT_CANNOT_DRAW);
    println!(
        "EFFECT_CANNOT_DISABLE_SUMMON {}",
        c::EFFECT_CANNOT_DISABLE_SUMMON
    );
    println!(
        "EFFECT_CANNOT_DISABLE_SPSUMMON {}",
        c::EFFECT_CANNOT_DISABLE_SPSUMMON
    );
    println!(
        "EFFECT_SET_SUMMON_COUNT_LIMIT {}",
        c::EFFECT_SET_SUMMON_COUNT_LIMIT
    );
    println!("EFFECT_EXTRA_SUMMON_COUNT {}", c::EFFECT_EXTRA_SUMMON_COUNT);
    println!("EFFECT_SPSUMMON_CONDITION {}", c::EFFECT_SPSUMMON_CONDITION);
    println!("EFFECT_REVIVE_LIMIT {}", c::EFFECT_REVIVE_LIMIT);
    println!("EFFECT_SUMMON_PROC {}", c::EFFECT_SUMMON_PROC);
    println!("EFFECT_LIMIT_SUMMON_PROC {}", c::EFFECT_LIMIT_SUMMON_PROC);
    println!("EFFECT_SPSUMMON_PROC {}", c::EFFECT_SPSUMMON_PROC);
    println!("EFFECT_EXTRA_SET_COUNT {}", c::EFFECT_EXTRA_SET_COUNT);
    println!("EFFECT_SET_PROC {}", c::EFFECT_SET_PROC);
    println!("EFFECT_LIMIT_SET_PROC {}", c::EFFECT_LIMIT_SET_PROC);
    println!("EFFECT_DEVINE_LIGHT {}", c::EFFECT_DEVINE_LIGHT);
    println!(
        "EFFECT_CANNOT_DISABLE_FLIP_SUMMON {}",
        c::EFFECT_CANNOT_DISABLE_FLIP_SUMMON
    );
    println!("EFFECT_INDESTRUCTABLE {}", c::EFFECT_INDESTRUCTABLE);
    println!(
        "EFFECT_INDESTRUCTABLE_EFFECT {}",
        c::EFFECT_INDESTRUCTABLE_EFFECT
    );
    println!(
        "EFFECT_INDESTRUCTABLE_BATTLE {}",
        c::EFFECT_INDESTRUCTABLE_BATTLE
    );
    println!("EFFECT_UNRELEASABLE_SUM {}", c::EFFECT_UNRELEASABLE_SUM);
    println!(
        "EFFECT_UNRELEASABLE_NONSUM {}",
        c::EFFECT_UNRELEASABLE_NONSUM
    );
    println!("EFFECT_DESTROY_SUBSTITUTE {}", c::EFFECT_DESTROY_SUBSTITUTE);
    println!("EFFECT_CANNOT_RELEASE {}", c::EFFECT_CANNOT_RELEASE);
    println!(
        "EFFECT_INDESTRUCTABLE_COUNT {}",
        c::EFFECT_INDESTRUCTABLE_COUNT
    );
    println!(
        "EFFECT_UNRELEASABLE_EFFECT {}",
        c::EFFECT_UNRELEASABLE_EFFECT
    );
    println!("EFFECT_DESTROY_REPLACE {}", c::EFFECT_DESTROY_REPLACE);
    println!("EFFECT_RELEASE_REPLACE {}", c::EFFECT_RELEASE_REPLACE);
    println!("EFFECT_SEND_REPLACE {}", c::EFFECT_SEND_REPLACE);
    println!(
        "EFFECT_CANNOT_DISCARD_HAND {}",
        c::EFFECT_CANNOT_DISCARD_HAND
    );
    println!(
        "EFFECT_CANNOT_DISCARD_DECK {}",
        c::EFFECT_CANNOT_DISCARD_DECK
    );
    println!("EFFECT_CANNOT_USE_AS_COST {}", c::EFFECT_CANNOT_USE_AS_COST);
    println!(
        "EFFECT_CANNOT_PLACE_COUNTER {}",
        c::EFFECT_CANNOT_PLACE_COUNTER
    );
    println!(
        "EFFECT_CANNOT_TO_GRAVE_AS_COST {}",
        c::EFFECT_CANNOT_TO_GRAVE_AS_COST
    );
    println!(
        "EFFECT_LEAVE_FIELD_REDIRECT {}",
        c::EFFECT_LEAVE_FIELD_REDIRECT
    );
    println!("EFFECT_TO_HAND_REDIRECT {}", c::EFFECT_TO_HAND_REDIRECT);
    println!("EFFECT_TO_DECK_REDIRECT {}", c::EFFECT_TO_DECK_REDIRECT);
    println!("EFFECT_TO_GRAVE_REDIRECT {}", c::EFFECT_TO_GRAVE_REDIRECT);
    println!("EFFECT_REMOVE_REDIRECT {}", c::EFFECT_REMOVE_REDIRECT);
    println!("EFFECT_CANNOT_TO_HAND {}", c::EFFECT_CANNOT_TO_HAND);
    println!("EFFECT_CANNOT_TO_DECK {}", c::EFFECT_CANNOT_TO_DECK);
    println!("EFFECT_CANNOT_REMOVE {}", c::EFFECT_CANNOT_REMOVE);
    println!("EFFECT_CANNOT_TO_GRAVE {}", c::EFFECT_CANNOT_TO_GRAVE);
    println!("EFFECT_CANNOT_TURN_SET {}", c::EFFECT_CANNOT_TURN_SET);
    println!(
        "EFFECT_CANNOT_BE_BATTLE_TARGET {}",
        c::EFFECT_CANNOT_BE_BATTLE_TARGET
    );
    println!(
        "EFFECT_CANNOT_BE_EFFECT_TARGET {}",
        c::EFFECT_CANNOT_BE_EFFECT_TARGET
    );
    println!(
        "EFFECT_IGNORE_BATTLE_TARGET {}",
        c::EFFECT_IGNORE_BATTLE_TARGET
    );
    println!(
        "EFFECT_CANNOT_DIRECT_ATTACK {}",
        c::EFFECT_CANNOT_DIRECT_ATTACK
    );
    println!("EFFECT_DIRECT_ATTACK {}", c::EFFECT_DIRECT_ATTACK);
    println!("EFFECT_GEMINI_STATUS {}", c::EFFECT_GEMINI_STATUS);
    println!("EFFECT_EQUIP_LIMIT {}", c::EFFECT_EQUIP_LIMIT);
    println!("EFFECT_GEMINI_SUMMONABLE {}", c::EFFECT_GEMINI_SUMMONABLE);
    println!("EFFECT_UNION_LIMIT {}", c::EFFECT_UNION_LIMIT);
    println!("EFFECT_REVERSE_DAMAGE {}", c::EFFECT_REVERSE_DAMAGE);
    println!("EFFECT_REVERSE_RECOVER {}", c::EFFECT_REVERSE_RECOVER);
    println!("EFFECT_CHANGE_DAMAGE {}", c::EFFECT_CHANGE_DAMAGE);
    println!("EFFECT_REFLECT_DAMAGE {}", c::EFFECT_REFLECT_DAMAGE);
    println!("EFFECT_CANNOT_ATTACK {}", c::EFFECT_CANNOT_ATTACK);
    println!(
        "EFFECT_CANNOT_ATTACK_ANNOUNCE {}",
        c::EFFECT_CANNOT_ATTACK_ANNOUNCE
    );
    println!(
        "EFFECT_CANNOT_CHANGE_POS_E {}",
        c::EFFECT_CANNOT_CHANGE_POS_E
    );
    println!("EFFECT_ACTIVATE_COST {}", c::EFFECT_ACTIVATE_COST);
    println!("EFFECT_SUMMON_COST {}", c::EFFECT_SUMMON_COST);
    println!("EFFECT_SPSUMMON_COST {}", c::EFFECT_SPSUMMON_COST);
    println!("EFFECT_FLIPSUMMON_COST {}", c::EFFECT_FLIPSUMMON_COST);
    println!("EFFECT_MSET_COST {}", c::EFFECT_MSET_COST);
    println!("EFFECT_SSET_COST {}", c::EFFECT_SSET_COST);
    println!("EFFECT_ATTACK_COST {}", c::EFFECT_ATTACK_COST);
    println!("EFFECT_UPDATE_ATTACK {}", c::EFFECT_UPDATE_ATTACK);
    println!("EFFECT_SET_ATTACK {}", c::EFFECT_SET_ATTACK);
    println!("EFFECT_SET_ATTACK_FINAL {}", c::EFFECT_SET_ATTACK_FINAL);
    println!("EFFECT_SET_BASE_ATTACK {}", c::EFFECT_SET_BASE_ATTACK);
    println!("EFFECT_UPDATE_DEFENSE {}", c::EFFECT_UPDATE_DEFENSE);
    println!("EFFECT_SET_DEFENSE {}", c::EFFECT_SET_DEFENSE);
    println!("EFFECT_SET_DEFENSE_FINAL {}", c::EFFECT_SET_DEFENSE_FINAL);
    println!("EFFECT_SET_BASE_DEFENSE {}", c::EFFECT_SET_BASE_DEFENSE);
    println!("EFFECT_REVERSE_UPDATE {}", c::EFFECT_REVERSE_UPDATE);
    println!("EFFECT_SWAP_AD {}", c::EFFECT_SWAP_AD);
    println!("EFFECT_SWAP_BASE_AD {}", c::EFFECT_SWAP_BASE_AD);
    println!("EFFECT_SWAP_ATTACK_FINAL {}", c::EFFECT_SWAP_ATTACK_FINAL);
    println!("EFFECT_SWAP_DEFENSE_FINAL {}", c::EFFECT_SWAP_DEFENSE_FINAL);
    println!("EFFECT_ADD_CODE {}", c::EFFECT_ADD_CODE);
    println!("EFFECT_CHANGE_CODE {}", c::EFFECT_CHANGE_CODE);
    println!("EFFECT_ADD_TYPE {}", c::EFFECT_ADD_TYPE);
    println!("EFFECT_REMOVE_TYPE {}", c::EFFECT_REMOVE_TYPE);
    println!("EFFECT_CHANGE_TYPE {}", c::EFFECT_CHANGE_TYPE);
    println!("EFFECT_REMOVE_CODE {}", c::EFFECT_REMOVE_CODE);
    println!("EFFECT_ADD_RACE {}", c::EFFECT_ADD_RACE);
    println!("EFFECT_REMOVE_RACE {}", c::EFFECT_REMOVE_RACE);
    println!("EFFECT_CHANGE_RACE {}", c::EFFECT_CHANGE_RACE);
    println!("EFFECT_ADD_ATTRIBUTE {}", c::EFFECT_ADD_ATTRIBUTE);
    println!("EFFECT_REMOVE_ATTRIBUTE {}", c::EFFECT_REMOVE_ATTRIBUTE);
    println!("EFFECT_CHANGE_ATTRIBUTE {}", c::EFFECT_CHANGE_ATTRIBUTE);
    println!("EFFECT_UPDATE_LEVEL {}", c::EFFECT_UPDATE_LEVEL);
    println!("EFFECT_CHANGE_LEVEL {}", c::EFFECT_CHANGE_LEVEL);
    println!("EFFECT_UPDATE_RANK {}", c::EFFECT_UPDATE_RANK);
    println!("EFFECT_CHANGE_RANK {}", c::EFFECT_CHANGE_RANK);
    println!("EFFECT_UPDATE_LSCALE {}", c::EFFECT_UPDATE_LSCALE);
    println!("EFFECT_CHANGE_LSCALE {}", c::EFFECT_CHANGE_LSCALE);
    println!("EFFECT_UPDATE_RSCALE {}", c::EFFECT_UPDATE_RSCALE);
    println!("EFFECT_CHANGE_RSCALE {}", c::EFFECT_CHANGE_RSCALE);
    println!("EFFECT_SET_POSITION {}", c::EFFECT_SET_POSITION);
    println!("EFFECT_SELF_DESTROY {}", c::EFFECT_SELF_DESTROY);
    println!("EFFECT_SELF_TOGRAVE {}", c::EFFECT_SELF_TOGRAVE);
    println!("EFFECT_DOUBLE_TRIBUTE {}", c::EFFECT_DOUBLE_TRIBUTE);
    println!("EFFECT_DECREASE_TRIBUTE {}", c::EFFECT_DECREASE_TRIBUTE);
    println!(
        "EFFECT_DECREASE_TRIBUTE_SET {}",
        c::EFFECT_DECREASE_TRIBUTE_SET
    );
    println!("EFFECT_EXTRA_RELEASE {}", c::EFFECT_EXTRA_RELEASE);
    println!("EFFECT_TRIBUTE_LIMIT {}", c::EFFECT_TRIBUTE_LIMIT);
    println!("EFFECT_EXTRA_RELEASE_SUM {}", c::EFFECT_EXTRA_RELEASE_SUM);
    println!("EFFECT_TRIPLE_TRIBUTE {}", c::EFFECT_TRIPLE_TRIBUTE);
    println!("EFFECT_ADD_EXTRA_TRIBUTE {}", c::EFFECT_ADD_EXTRA_TRIBUTE);
    println!(
        "EFFECT_EXTRA_RELEASE_NONSUM {}",
        c::EFFECT_EXTRA_RELEASE_NONSUM
    );
    println!("EFFECT_PUBLIC {}", c::EFFECT_PUBLIC);
    println!("EFFECT_COUNTER_PERMIT {}", c::EFFECT_COUNTER_PERMIT);
    println!("EFFECT_COUNTER_LIMIT {}", c::EFFECT_COUNTER_LIMIT);
    println!("EFFECT_RCOUNTER_REPLACE {}", c::EFFECT_RCOUNTER_REPLACE);
    println!("EFFECT_LPCOST_CHANGE {}", c::EFFECT_LPCOST_CHANGE);
    println!("EFFECT_LPCOST_REPLACE {}", c::EFFECT_LPCOST_REPLACE);
    println!("EFFECT_SKIP_DP {}", c::EFFECT_SKIP_DP);
    println!("EFFECT_SKIP_SP {}", c::EFFECT_SKIP_SP);
    println!("EFFECT_SKIP_M1 {}", c::EFFECT_SKIP_M1);
    println!("EFFECT_SKIP_BP {}", c::EFFECT_SKIP_BP);
    println!("EFFECT_SKIP_M2 {}", c::EFFECT_SKIP_M2);
    println!("EFFECT_CANNOT_BP {}", c::EFFECT_CANNOT_BP);
    println!("EFFECT_CANNOT_M2 {}", c::EFFECT_CANNOT_M2);
    println!("EFFECT_CANNOT_EP {}", c::EFFECT_CANNOT_EP);
    println!("EFFECT_SKIP_TURN {}", c::EFFECT_SKIP_TURN);
    println!("EFFECT_SKIP_EP {}", c::EFFECT_SKIP_EP);
    println!("EFFECT_DEFENSE_ATTACK {}", c::EFFECT_DEFENSE_ATTACK);
    println!("EFFECT_MUST_ATTACK {}", c::EFFECT_MUST_ATTACK);
    println!("EFFECT_FIRST_ATTACK {}", c::EFFECT_FIRST_ATTACK);
    println!("EFFECT_ATTACK_ALL {}", c::EFFECT_ATTACK_ALL);
    println!("EFFECT_EXTRA_ATTACK {}", c::EFFECT_EXTRA_ATTACK);
    println!("EFFECT_ONLY_BE_ATTACKED {}", c::EFFECT_ONLY_BE_ATTACKED);
    println!("EFFECT_ATTACK_DISABLED {}", c::EFFECT_ATTACK_DISABLED);
    println!("EFFECT_CHANGE_BATTLE_STAT {}", c::EFFECT_CHANGE_BATTLE_STAT);
    println!("EFFECT_NO_BATTLE_DAMAGE {}", c::EFFECT_NO_BATTLE_DAMAGE);
    println!(
        "EFFECT_AVOID_BATTLE_DAMAGE {}",
        c::EFFECT_AVOID_BATTLE_DAMAGE
    );
    println!(
        "EFFECT_REFLECT_BATTLE_DAMAGE {}",
        c::EFFECT_REFLECT_BATTLE_DAMAGE
    );
    println!("EFFECT_PIERCE {}", c::EFFECT_PIERCE);
    println!(
        "EFFECT_BATTLE_DESTROY_REDIRECT {}",
        c::EFFECT_BATTLE_DESTROY_REDIRECT
    );
    println!(
        "EFFECT_BATTLE_DAMAGE_TO_EFFECT {}",
        c::EFFECT_BATTLE_DAMAGE_TO_EFFECT
    );
    println!("EFFECT_BOTH_BATTLE_DAMAGE {}", c::EFFECT_BOTH_BATTLE_DAMAGE);
    println!("EFFECT_ALSO_BATTLE_DAMAGE {}", c::EFFECT_ALSO_BATTLE_DAMAGE);
    println!(
        "EFFECT_CHANGE_BATTLE_DAMAGE {}",
        c::EFFECT_CHANGE_BATTLE_DAMAGE
    );
    println!("EFFECT_TOSS_COIN_REPLACE {}", c::EFFECT_TOSS_COIN_REPLACE);
    println!("EFFECT_TOSS_DICE_REPLACE {}", c::EFFECT_TOSS_DICE_REPLACE);
    println!("EFFECT_TOSS_COIN_CHOOSE {}", c::EFFECT_TOSS_COIN_CHOOSE);
    println!("EFFECT_TOSS_DICE_CHOOSE {}", c::EFFECT_TOSS_DICE_CHOOSE);
    println!("EFFECT_FUSION_MATERIAL {}", c::EFFECT_FUSION_MATERIAL);
    println!("EFFECT_CHAIN_MATERIAL {}", c::EFFECT_CHAIN_MATERIAL);
    println!("EFFECT_SYNCHRO_MATERIAL {}", c::EFFECT_SYNCHRO_MATERIAL);
    println!("EFFECT_XYZ_MATERIAL {}", c::EFFECT_XYZ_MATERIAL);
    println!("EFFECT_FUSION_SUBSTITUTE {}", c::EFFECT_FUSION_SUBSTITUTE);
    println!(
        "EFFECT_CANNOT_BE_FUSION_MATERIAL {}",
        c::EFFECT_CANNOT_BE_FUSION_MATERIAL
    );
    println!(
        "EFFECT_CANNOT_BE_SYNCHRO_MATERIAL {}",
        c::EFFECT_CANNOT_BE_SYNCHRO_MATERIAL
    );
    println!(
        "EFFECT_SYNCHRO_MATERIAL_CUSTOM {}",
        c::EFFECT_SYNCHRO_MATERIAL_CUSTOM
    );
    println!(
        "EFFECT_CANNOT_BE_XYZ_MATERIAL {}",
        c::EFFECT_CANNOT_BE_XYZ_MATERIAL
    );
    println!(
        "EFFECT_CANNOT_BE_LINK_MATERIAL {}",
        c::EFFECT_CANNOT_BE_LINK_MATERIAL
    );
    println!("EFFECT_SYNCHRO_LEVEL {}", c::EFFECT_SYNCHRO_LEVEL);
    println!("EFFECT_RITUAL_LEVEL {}", c::EFFECT_RITUAL_LEVEL);
    println!("EFFECT_XYZ_LEVEL {}", c::EFFECT_XYZ_LEVEL);
    println!(
        "EFFECT_EXTRA_RITUAL_MATERIAL {}",
        c::EFFECT_EXTRA_RITUAL_MATERIAL
    );
    println!("EFFECT_NONTUNER {}", c::EFFECT_NONTUNER);
    println!(
        "EFFECT_OVERLAY_REMOVE_REPLACE {}",
        c::EFFECT_OVERLAY_REMOVE_REPLACE
    );
    println!("EFFECT_CANNOT_BE_MATERIAL {}", c::EFFECT_CANNOT_BE_MATERIAL);
    println!("EFFECT_PRE_MONSTER {}", c::EFFECT_PRE_MONSTER);
    println!("EFFECT_MATERIAL_CHECK {}", c::EFFECT_MATERIAL_CHECK);
    println!("EFFECT_DISABLE_FIELD {}", c::EFFECT_DISABLE_FIELD);
    println!("EFFECT_USE_EXTRA_MZONE {}", c::EFFECT_USE_EXTRA_MZONE);
    println!("EFFECT_USE_EXTRA_SZONE {}", c::EFFECT_USE_EXTRA_SZONE);
    println!("EFFECT_MAX_MZONE {}", c::EFFECT_MAX_MZONE);
    println!("EFFECT_MAX_SZONE {}", c::EFFECT_MAX_SZONE);
    println!("EFFECT_MUST_USE_MZONE {}", c::EFFECT_MUST_USE_MZONE);
    println!("EFFECT_BECOME_LINKED_ZONE {}", c::EFFECT_BECOME_LINKED_ZONE);
    println!(
        "EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE {}",
        c::EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE
    );
    println!("EFFECT_HAND_LIMIT {}", c::EFFECT_HAND_LIMIT);
    println!("EFFECT_DRAW_COUNT {}", c::EFFECT_DRAW_COUNT);
    println!(
        "EFFECT_SPIRIT_DONOT_RETURN {}",
        c::EFFECT_SPIRIT_DONOT_RETURN
    );
    println!(
        "EFFECT_SPIRIT_MAYNOT_RETURN {}",
        c::EFFECT_SPIRIT_MAYNOT_RETURN
    );
    println!("EFFECT_CHANGE_ENVIRONMENT {}", c::EFFECT_CHANGE_ENVIRONMENT);
    println!("EFFECT_NECRO_VALLEY {}", c::EFFECT_NECRO_VALLEY);
    println!("EFFECT_FORBIDDEN {}", c::EFFECT_FORBIDDEN);
    println!("EFFECT_NECRO_VALLEY_IM {}", c::EFFECT_NECRO_VALLEY_IM);
    println!("EFFECT_REVERSE_DECK {}", c::EFFECT_REVERSE_DECK);
    println!(
        "EFFECT_REMOVE_BRAINWASHING {}",
        c::EFFECT_REMOVE_BRAINWASHING
    );
    println!("EFFECT_BP_TWICE {}", c::EFFECT_BP_TWICE);
    println!("EFFECT_UNIQUE_CHECK {}", c::EFFECT_UNIQUE_CHECK);
    println!("EFFECT_MATCH_KILL {}", c::EFFECT_MATCH_KILL);
    println!("EFFECT_SYNCHRO_CHECK {}", c::EFFECT_SYNCHRO_CHECK);
    println!("EFFECT_QP_ACT_IN_NTPHAND {}", c::EFFECT_QP_ACT_IN_NTPHAND);
    println!("EFFECT_MUST_BE_SMATERIAL {}", c::EFFECT_MUST_BE_SMATERIAL);
    println!(
        "EFFECT_TO_GRAVE_REDIRECT_CB {}",
        c::EFFECT_TO_GRAVE_REDIRECT_CB
    );
    println!("EFFECT_CHANGE_LEVEL_FINAL {}", c::EFFECT_CHANGE_LEVEL_FINAL);
    println!("EFFECT_CHANGE_RANK_FINAL {}", c::EFFECT_CHANGE_RANK_FINAL);
    println!("EFFECT_MUST_BE_FMATERIAL {}", c::EFFECT_MUST_BE_FMATERIAL);
    println!("EFFECT_MUST_BE_XMATERIAL {}", c::EFFECT_MUST_BE_XMATERIAL);
    println!("EFFECT_MUST_BE_LMATERIAL {}", c::EFFECT_MUST_BE_LMATERIAL);
    println!("EFFECT_SPSUMMON_PROC_G {}", c::EFFECT_SPSUMMON_PROC_G);
    println!(
        "EFFECT_SPSUMMON_COUNT_LIMIT {}",
        c::EFFECT_SPSUMMON_COUNT_LIMIT
    );
    println!(
        "EFFECT_LEFT_SPSUMMON_COUNT {}",
        c::EFFECT_LEFT_SPSUMMON_COUNT
    );
    println!(
        "EFFECT_CANNOT_SELECT_BATTLE_TARGET {}",
        c::EFFECT_CANNOT_SELECT_BATTLE_TARGET
    );
    println!(
        "EFFECT_CANNOT_SELECT_EFFECT_TARGET {}",
        c::EFFECT_CANNOT_SELECT_EFFECT_TARGET
    );
    println!("EFFECT_ADD_SETCODE {}", c::EFFECT_ADD_SETCODE);
    println!("EFFECT_NO_EFFECT_DAMAGE {}", c::EFFECT_NO_EFFECT_DAMAGE);
    println!("EFFECT_UNSUMMONABLE_CARD {}", c::EFFECT_UNSUMMONABLE_CARD);
    println!(
        "EFFECT_DISCARD_COST_CHANGE {}",
        c::EFFECT_DISCARD_COST_CHANGE
    );
    println!("EFFECT_HAND_SYNCHRO {}", c::EFFECT_HAND_SYNCHRO);
    println!(
        "EFFECT_ONLY_ATTACK_MONSTER {}",
        c::EFFECT_ONLY_ATTACK_MONSTER
    );
    println!(
        "EFFECT_MUST_ATTACK_MONSTER {}",
        c::EFFECT_MUST_ATTACK_MONSTER
    );
    println!(
        "EFFECT_PATRICIAN_OF_DARKNESS {}",
        c::EFFECT_PATRICIAN_OF_DARKNESS
    );
    println!(
        "EFFECT_EXTRA_ATTACK_MONSTER {}",
        c::EFFECT_EXTRA_ATTACK_MONSTER
    );
    println!("EFFECT_UNION_STATUS {}", c::EFFECT_UNION_STATUS);
    println!("EFFECT_OLDUNION_STATUS {}", c::EFFECT_OLDUNION_STATUS);
    println!("EFFECT_REMOVE_SETCODE {}", c::EFFECT_REMOVE_SETCODE);
    println!("EFFECT_CHANGE_SETCODE {}", c::EFFECT_CHANGE_SETCODE);
    println!(
        "EFFECT_EXTRA_FUSION_MATERIAL {}",
        c::EFFECT_EXTRA_FUSION_MATERIAL
    );
    println!(
        "EFFECT_EXTRA_PENDULUM_SUMMON {}",
        c::EFFECT_EXTRA_PENDULUM_SUMMON
    );
    println!("EFFECT_IRON_WALL {}", c::EFFECT_IRON_WALL);
    println!("EFFECT_CANNOT_LOSE_DECK {}", c::EFFECT_CANNOT_LOSE_DECK);
    println!("EFFECT_CANNOT_LOSE_LP {}", c::EFFECT_CANNOT_LOSE_LP);
    println!("EFFECT_CANNOT_LOSE_EFFECT {}", c::EFFECT_CANNOT_LOSE_EFFECT);
    println!("EFFECT_BP_FIRST_TURN {}", c::EFFECT_BP_FIRST_TURN);
    println!("EFFECT_UNSTOPPABLE_ATTACK {}", c::EFFECT_UNSTOPPABLE_ATTACK);
    println!("EFFECT_ALLOW_NEGATIVE {}", c::EFFECT_ALLOW_NEGATIVE);
    println!("EFFECT_SELF_ATTACK {}", c::EFFECT_SELF_ATTACK);
    println!("EFFECT_BECOME_QUICK {}", c::EFFECT_BECOME_QUICK);
    println!("EFFECT_LEVEL_RANK {}", c::EFFECT_LEVEL_RANK);
    println!("EFFECT_RANK_LEVEL {}", c::EFFECT_RANK_LEVEL);
    println!("EFFECT_LEVEL_RANK_S {}", c::EFFECT_LEVEL_RANK_S);
    println!("EFFECT_RANK_LEVEL_S {}", c::EFFECT_RANK_LEVEL_S);
    println!("EFFECT_UPDATE_LINK {}", c::EFFECT_UPDATE_LINK);
    println!("EFFECT_CHANGE_LINK {}", c::EFFECT_CHANGE_LINK);
    println!("EFFECT_CHANGE_LINK_FINAL {}", c::EFFECT_CHANGE_LINK_FINAL);
    println!("EFFECT_ADD_LINKMARKER {}", c::EFFECT_ADD_LINKMARKER);
    println!("EFFECT_REMOVE_LINKMARKER {}", c::EFFECT_REMOVE_LINKMARKER);
    println!("EFFECT_CHANGE_LINKMARKER {}", c::EFFECT_CHANGE_LINKMARKER);
    println!(
        "EFFECT_FORCE_NORMAL_SUMMON_POSITION {}",
        c::EFFECT_FORCE_NORMAL_SUMMON_POSITION
    );
    println!(
        "EFFECT_FORCE_SPSUMMON_POSITION {}",
        c::EFFECT_FORCE_SPSUMMON_POSITION
    );
    println!("EFFECT_DARKNESS_HIDE {}", c::EFFECT_DARKNESS_HIDE);
    println!(
        "EFFECT_NORMAL_SUMMON_FACEUP_DEFENSE {}",
        c::EFFECT_NORMAL_SUMMON_FACEUP_DEFENSE
    );
    println!("EVENT_STARTUP {}", c::EVENT_STARTUP);
    println!("EVENT_FLIP {}", c::EVENT_FLIP);
    println!("EVENT_FREE_CHAIN {}", c::EVENT_FREE_CHAIN);
    println!("EVENT_DESTROY {}", c::EVENT_DESTROY);
    println!("EVENT_REMOVE {}", c::EVENT_REMOVE);
    println!("EVENT_TO_HAND {}", c::EVENT_TO_HAND);
    println!("EVENT_TO_DECK {}", c::EVENT_TO_DECK);
    println!("EVENT_TO_GRAVE {}", c::EVENT_TO_GRAVE);
    println!("EVENT_LEAVE_FIELD {}", c::EVENT_LEAVE_FIELD);
    println!("EVENT_CHANGE_POS {}", c::EVENT_CHANGE_POS);
    println!("EVENT_RELEASE {}", c::EVENT_RELEASE);
    println!("EVENT_DISCARD {}", c::EVENT_DISCARD);
    println!("EVENT_LEAVE_FIELD_P {}", c::EVENT_LEAVE_FIELD_P);
    println!("EVENT_CHAIN_SOLVING {}", c::EVENT_CHAIN_SOLVING);
    println!("EVENT_CHAIN_ACTIVATING {}", c::EVENT_CHAIN_ACTIVATING);
    println!("EVENT_CHAIN_SOLVED {}", c::EVENT_CHAIN_SOLVED);
    println!("EVENT_CHAIN_NEGATED {}", c::EVENT_CHAIN_NEGATED);
    println!("EVENT_CHAIN_DISABLED {}", c::EVENT_CHAIN_DISABLED);
    println!("EVENT_CHAIN_END {}", c::EVENT_CHAIN_END);
    println!("EVENT_CHAINING {}", c::EVENT_CHAINING);
    println!("EVENT_BECOME_TARGET {}", c::EVENT_BECOME_TARGET);
    println!("EVENT_DESTROYED {}", c::EVENT_DESTROYED);
    println!("EVENT_MOVE {}", c::EVENT_MOVE);
    println!("EVENT_LEAVE_GRAVE {}", c::EVENT_LEAVE_GRAVE);
    println!("EVENT_ADJUST {}", c::EVENT_ADJUST);
    println!("EVENT_BREAK_EFFECT {}", c::EVENT_BREAK_EFFECT);
    println!("EVENT_SUMMON_SUCCESS {}", c::EVENT_SUMMON_SUCCESS);
    println!("EVENT_FLIP_SUMMON_SUCCESS {}", c::EVENT_FLIP_SUMMON_SUCCESS);
    println!("EVENT_SPSUMMON_SUCCESS {}", c::EVENT_SPSUMMON_SUCCESS);
    println!("EVENT_SUMMON {}", c::EVENT_SUMMON);
    println!("EVENT_FLIP_SUMMON {}", c::EVENT_FLIP_SUMMON);
    println!("EVENT_SPSUMMON {}", c::EVENT_SPSUMMON);
    println!("EVENT_MSET {}", c::EVENT_MSET);
    println!("EVENT_SSET {}", c::EVENT_SSET);
    println!("EVENT_BE_MATERIAL {}", c::EVENT_BE_MATERIAL);
    println!("EVENT_BE_PRE_MATERIAL {}", c::EVENT_BE_PRE_MATERIAL);
    println!("EVENT_DRAW {}", c::EVENT_DRAW);
    println!("EVENT_DAMAGE {}", c::EVENT_DAMAGE);
    println!("EVENT_RECOVER {}", c::EVENT_RECOVER);
    println!("EVENT_PREDRAW {}", c::EVENT_PREDRAW);
    println!("EVENT_SUMMON_NEGATED {}", c::EVENT_SUMMON_NEGATED);
    println!("EVENT_FLIP_SUMMON_NEGATED {}", c::EVENT_FLIP_SUMMON_NEGATED);
    println!("EVENT_SPSUMMON_NEGATED {}", c::EVENT_SPSUMMON_NEGATED);
    println!("EVENT_CONTROL_CHANGED {}", c::EVENT_CONTROL_CHANGED);
    println!("EVENT_EQUIP {}", c::EVENT_EQUIP);
    println!("EVENT_ATTACK_ANNOUNCE {}", c::EVENT_ATTACK_ANNOUNCE);
    println!("EVENT_BE_BATTLE_TARGET {}", c::EVENT_BE_BATTLE_TARGET);
    println!("EVENT_BATTLE_START {}", c::EVENT_BATTLE_START);
    println!("EVENT_BATTLE_CONFIRM {}", c::EVENT_BATTLE_CONFIRM);
    println!(
        "EVENT_PRE_DAMAGE_CALCULATE {}",
        c::EVENT_PRE_DAMAGE_CALCULATE
    );
    println!("EVENT_PRE_BATTLE_DAMAGE {}", c::EVENT_PRE_BATTLE_DAMAGE);
    println!("EVENT_BATTLED {}", c::EVENT_BATTLED);
    println!("EVENT_BATTLE_DESTROYING {}", c::EVENT_BATTLE_DESTROYING);
    println!("EVENT_BATTLE_DESTROYED {}", c::EVENT_BATTLE_DESTROYED);
    println!("EVENT_DAMAGE_STEP_END {}", c::EVENT_DAMAGE_STEP_END);
    println!("EVENT_ATTACK_DISABLED {}", c::EVENT_ATTACK_DISABLED);
    println!("EVENT_BATTLE_DAMAGE {}", c::EVENT_BATTLE_DAMAGE);
    println!("EVENT_TOSS_DICE {}", c::EVENT_TOSS_DICE);
    println!("EVENT_TOSS_COIN {}", c::EVENT_TOSS_COIN);
    println!("EVENT_TOSS_COIN_NEGATE {}", c::EVENT_TOSS_COIN_NEGATE);
    println!("EVENT_TOSS_DICE_NEGATE {}", c::EVENT_TOSS_DICE_NEGATE);
    println!("EVENT_LEVEL_UP {}", c::EVENT_LEVEL_UP);
    println!("EVENT_PAY_LPCOST {}", c::EVENT_PAY_LPCOST);
    println!("EVENT_DETACH_MATERIAL {}", c::EVENT_DETACH_MATERIAL);
    println!("EVENT_TURN_END {}", c::EVENT_TURN_END);
    println!("EVENT_CONFIRM {}", c::EVENT_CONFIRM);
    println!("EVENT_TOHAND_CONFIRM {}", c::EVENT_TOHAND_CONFIRM);
    println!("EVENT_PHASE {}", c::EVENT_PHASE);
    println!("EVENT_PHASE_START {}", c::EVENT_PHASE_START);
    println!("EVENT_ADD_COUNTER {}", c::EVENT_ADD_COUNTER);
    println!("EVENT_REMOVE_COUNTER {}", c::EVENT_REMOVE_COUNTER);
    println!("EVENT_CUSTOM {}", c::EVENT_CUSTOM);
    println!("DOUBLE_DAMAGE {}", c::DOUBLE_DAMAGE);
    println!("HALF_DAMAGE {}", c::HALF_DAMAGE);
    println!("TRUE {}", c::TRUE);
    println!("FALSE {}", c::FALSE);
    println!("LOCATION_FZONE {}", c::LOCATION_FZONE);
    println!("LOCATION_PZONE {}", c::LOCATION_PZONE);
    println!("LOCATION_STZONE {}", c::LOCATION_STZONE);
    println!("LOCATION_MMZONE {}", c::LOCATION_MMZONE);
    println!("LOCATION_EMZONE {}", c::LOCATION_EMZONE);
    println!("LOCATION_DECKBOT {}", c::LOCATION_DECKBOT);
    println!("LOCATION_DECKSHF {}", c::LOCATION_DECKSHF);
    println!("PLAYER_EITHER {}", c::PLAYER_EITHER);
    println!("COIN_HEADS {}", c::COIN_HEADS);
    println!("COIN_TAILS {}", c::COIN_TAILS);
    println!("NO_FLIP_EFFECT {}", c::NO_FLIP_EFFECT);
    println!("PLAYER_SELFDES {}", c::PLAYER_SELFDES);
}

use engine::ai_support::legal_actions;
use engine::game::object_reads::Reader;
use engine::game::scenario::{GameRunner, GameScenario, P0};
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::events::GameEvent;
use engine::types::game_state::{CastPaymentMode, GameState, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaColor, ManaCost, ManaCostShard, ManaType};
use engine::types::phase::Phase;
use engine::types::zones::Zone;

const ADARKAR_WASTES_ORACLE: &str =
    "{T}: Add {C}.\n{T}: Add {W} or {U}. This land deals 1 damage to you.";
const MANA_CONFLUENCE_ORACLE: &str = "{T}, Pay 1 life: Add one mana of any color.";
const BOUNTIFUL_PROMENADE_ORACLE: &str =
    "This land enters tapped unless you have two or more opponents.\n{T}: Add {G} or {W}.";
const RAISE_THE_ALARM_ORACLE: &str = "Create two 1/1 white Soldier creature tokens.";

fn raise_the_alarm(scenario: &mut GameScenario) -> engine::types::identifiers::ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Raise the Alarm", true, RAISE_THE_ALARM_ORACLE)
        .with_mana_cost(ManaCost::Cost {
            shards: vec![ManaCostShard::White],
            generic: 1,
        })
        .id()
}

#[test]
fn autotap_reserves_free_colorless_painland_mode_for_generic_payment() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let adarkar_wastes = scenario
        .add_land_from_oracle(P0, "Adarkar Wastes", ADARKAR_WASTES_ORACLE)
        .id();
    let mana_confluence = scenario
        .add_land_from_oracle(P0, "Mana Confluence", MANA_CONFLUENCE_ORACLE)
        .id();
    let spell = raise_the_alarm(&mut scenario);

    let outcome = scenario.build().cast(spell).resolve();

    outcome.assert_life_delta(P0, -1);
    outcome.assert_zone(&[spell], Zone::Graveyard);
    assert!(outcome.state().objects[&adarkar_wastes].tapped);
    assert!(outcome.state().objects[&mana_confluence].tapped);
    assert!(outcome.events().iter().any(|event| {
        matches!(event, GameEvent::ManaAdded { source_id, mana_type: ManaType::Colorless, .. }
            if *source_id == adarkar_wastes)
    }));
    assert!(outcome.events().iter().any(|event| {
        matches!(event, GameEvent::ManaAdded { source_id, mana_type: ManaType::White, .. }
            if *source_id == mana_confluence)
    }));
    assert_eq!(outcome.state().battlefield.len(), 4);
}

#[test]
fn autotap_prefers_basic_lands_to_an_equivalent_free_dual_land() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let bountiful_promenade = scenario
        .add_land_from_oracle(P0, "Bountiful Promenade", BOUNTIFUL_PROMENADE_ORACLE)
        .id();
    let first_plains = scenario.add_basic_land(P0, ManaColor::White);
    let second_plains = scenario.add_basic_land(P0, ManaColor::White);
    let spell = raise_the_alarm(&mut scenario);

    let outcome = scenario.build().cast(spell).resolve();

    outcome.assert_life_delta(P0, 0);
    outcome.assert_zone(&[spell], Zone::Graveyard);
    assert!(outcome.state().objects[&first_plains].tapped);
    assert!(outcome.state().objects[&second_plains].tapped);
    assert!(!outcome.state().objects[&bountiful_promenade].tapped);
    assert_eq!(outcome.state().battlefield.len(), 5);
}

#[test]
fn autotap_prefers_basic_lands_to_a_painland_when_both_cover_the_cost() {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let adarkar_wastes = scenario
        .add_land_from_oracle(P0, "Adarkar Wastes", ADARKAR_WASTES_ORACLE)
        .id();
    let first_plains = scenario.add_basic_land(P0, ManaColor::White);
    let second_plains = scenario.add_basic_land(P0, ManaColor::White);
    let spell = raise_the_alarm(&mut scenario);

    let outcome = scenario.build().cast(spell).resolve();

    outcome.assert_life_delta(P0, 0);
    outcome.assert_zone(&[spell], Zone::Graveyard);
    assert!(outcome.state().objects[&first_plains].tapped);
    assert!(outcome.state().objects[&second_plains].tapped);
    assert!(!outcome.state().objects[&adarkar_wastes].tapped);
}

/// (name, type, rules text) of a permanent.
type Permanent = (&'static str, &'static str, &'static str);

const DIMIR_AQUEDUCT: Permanent = (
    "Dimir Aqueduct",
    "Land",
    "This land enters tapped.\nWhen this land enters, return a land you control to its owner's hand.\n{T}: Add {U}{B}.",
);
const LOTUS_PETAL: Permanent = (
    "Lotus Petal",
    "Artifact",
    "{T}, Sacrifice this artifact: Add one mana of any color.",
);
const DIMIR_SIGNET: Permanent = ("Dimir Signet", "Artifact", "{1}, {T}: Add {U}{B}.");
const WASTES: Permanent = ("Wastes", "Land", "{T}: Add {C}.");
const SWAMP: Permanent = ("Swamp", "Land", "{T}: Add {B}.");
const BLOOD_PET: Permanent = ("Blood Pet", "Creature", "Sacrifice this creature: Add {B}.");
const SOL_RING: Permanent = ("Sol Ring", "Artifact", "{T}: Add {C}{C}.");
const PEAT_BOG: Permanent = (
    "Peat Bog",
    "Land",
    "This land enters tapped with two depletion counters on it.\n{T}, Remove a depletion counter from this land: Add {B}{B}. If there are no depletion counters on this land, sacrifice it.",
);
const GEMSTONE_MINE: Permanent = (
    "Gemstone Mine",
    "Land",
    "This land enters with three mining counters on it.\n{T}, Remove a mining counter from this land: Add one mana of any color. If there are no mining counters on this land, sacrifice it.",
);
const CRYSTAL_VEIN: Permanent = (
    "Crystal Vein",
    "Land",
    "{T}: Add {C}.\n{T}, Sacrifice this land: Add {C}{C}.",
);
const ANCIENT_TOMB: Permanent = (
    "Ancient Tomb",
    "Land",
    "{T}: Add {C}{C}. This land deals 2 damage to you.",
);
const FURNACE_OF_RATH: Permanent = (
    "Furnace of Rath",
    "Enchantment",
    "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
);

const URZAS_ARMOR: Permanent = (
    "Urza's Armor",
    "Artifact",
    "If a source would deal damage to you, prevent 1 of that damage.",
);

const CITY_OF_BRASS: Permanent = (
    "City of Brass",
    "Land",
    "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
);
const MANA_CONFLUENCE: Permanent = ("Mana Confluence", "Land", MANA_CONFLUENCE_ORACLE);
const TREASURE: Permanent = (
    "Treasure",
    "Artifact",
    "{T}, Sacrifice this token: Add one mana of any color.",
);
const SHIVAN_REEF: Permanent = (
    "Shivan Reef",
    "Land",
    "{T}: Add {C}.\n{T}: Add {U} or {R}. This land deals 1 damage to you.",
);
const LLANOWAR_ELVES: Permanent = ("Llanowar Elves", "Creature", "{T}: Add {G}.");
const MANABARBS: Permanent = (
    "Manabarbs",
    "Enchantment",
    "Whenever a player taps a land for mana, this enchantment deals 1 damage to that player.",
);
const OVERABUNDANCE: Permanent = (
    "Overabundance",
    "Enchantment",
    "Whenever a player taps a land for mana, that player adds one mana of any type that land produced, and this enchantment deals 1 damage to the player.",
);
const YURLOK: Permanent = (
    "Yurlok of Scorch Thrash",
    "Creature",
    "A player losing unspent mana causes that player to lose that much life.",
);
const MANA_FLARE: Permanent = (
    "Mana Flare",
    "Enchantment",
    "Whenever a player taps a land for mana, that player adds one mana of any type that land produced.",
);
const MIND_STONE: Permanent = (
    "Mind Stone",
    "Artifact",
    "{T}: Add {C}.\n{1}, {T}, Sacrifice this artifact: Draw a card.",
);
const GRIZZLY_BEARS: Permanent = ("Grizzly Bears", "Creature", "");

/// P0's main phase with `permanents`, all untapped (Dimir Aqueduct enters tapped).
fn board(
    permanents: &[Permanent],
    hand: impl FnOnce(&mut GameScenario) -> ObjectId,
) -> (GameRunner, Vec<ObjectId>, ObjectId) {
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain);
    let ids: Vec<_> = permanents
        .iter()
        .map(|(name, kind, text)| match *kind {
            "Land" => scenario.add_land_from_oracle(P0, name, text).id(),
            "Creature" => scenario.add_creature_from_oracle(P0, name, 2, 2, text).id(),
            "Enchantment" => scenario.add_enchantment_from_oracle(P0, name, text).id(),
            _ => scenario.add_artifact_from_oracle(P0, name, text).id(),
        })
        .collect();
    for (id, permanent) in ids.iter().zip(permanents) {
        for (land, counter, count) in [(PEAT_BOG, "depletion", 2), (GEMSTONE_MINE, "mining", 1)] {
            if *permanent == land {
                scenario.with_counter(*id, CounterType::Generic(counter.to_owned()), count);
            }
        }
    }
    scenario.add_card_to_library_top(P0, "Island");
    let in_hand = hand(&mut scenario);
    let mut runner = scenario.build();
    for id in &ids {
        runner.state_mut().objects.get_mut(id).unwrap().tapped = false;
    }
    (runner, ids, in_hand)
}

/// The names of those `ids` that are still on the battlefield.
fn kept(state: &GameState, ids: &[ObjectId]) -> Vec<String> {
    ids.iter()
        .filter(|id| state.battlefield.contains(id))
        .map(|id| state.objects[id].name.clone())
        .collect()
}

/// "You gain 1 life." for this cost.
fn witness(scenario: &mut GameScenario, shards: &[ManaCostShard], generic: u32) -> ObjectId {
    scenario
        .add_spell_to_hand_from_oracle(P0, "Auto-pay Witness", false, "You gain 1 life.")
        .with_mana_cost(ManaCost::Cost {
            shards: shards.to_vec(),
            generic,
        })
        .id()
}

/// Cast [`witness`] by automatic payment. The permanents that stay.
fn kept_by_auto_payment(shards: &[ManaCostShard], generic: u32, on: &[Permanent]) -> Vec<String> {
    let (mut runner, ids, spell) = board(on, |scenario| witness(scenario, shards, generic));
    let outcome = runner.cast(spell).resolve();
    outcome.assert_zone(&[spell], Zone::Graveyard);
    outcome.assert_life_delta(P0, 1);
    kept(outcome.state(), &ids)
}

/// CR 701.21a: Dimir Aqueduct alone pays {2}. Lotus Petal isn't given up beside it. Mind Stone is
/// cast with the action that the engine offers, and the payment is read while it is on the stack.
#[test]
fn auto_payment_taps_a_two_mana_land_before_it_sacrifices_lotus_petal() {
    let (mut runner, ids, mind_stone) = board(&[DIMIR_AQUEDUCT, LOTUS_PETAL], |scenario| {
        scenario
            .add_spell_to_hand(P0, "Mind Stone", false)
            .as_artifact()
            .from_oracle_text(MIND_STONE.2)
            .with_mana_cost(ManaCost::generic(2))
            .id()
    });
    let mut offered = legal_actions(runner.state());
    offered.retain(|action| {
        matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == mind_stone)
    });
    assert!(
        matches!(
            offered[..],
            [GameAction::CastSpell {
                payment_mode: CastPaymentMode::Auto,
                ..
            }]
        ),
        "{offered:?}"
    );
    runner.act(offered.remove(0)).unwrap();
    let state = runner.state();
    assert_eq!(state.objects[&mind_stone].zone, Zone::Stack);
    assert_eq!(kept(state, &ids), ["Dimir Aqueduct", "Lotus Petal"]);
    assert_eq!(
        ids.iter()
            .map(|id| state.objects[id].tapped)
            .collect::<Vec<_>>(),
        [true, false]
    );
}

/// A permanent that the payment wouldn't use doesn't take the place of the one it keeps.
#[test]
fn auto_payment_keeps_spare_permanents_too() {
    for spare in [LOTUS_PETAL, BLOOD_PET] {
        let on = [DIMIR_AQUEDUCT, LOTUS_PETAL, LOTUS_PETAL, spare];
        assert_eq!(kept_by_auto_payment(&[], 2, &on), on.map(|(name, ..)| name));
    }
}

/// Crystal Vein can also be sacrificed, but it makes {C} without that.
#[test]
fn auto_payment_uses_the_other_ability_of_a_land() {
    let on = [DIMIR_AQUEDUCT, CRYSTAL_VEIN, LOTUS_PETAL];
    assert_eq!(kept_by_auto_payment(&[], 3, &on), on.map(|(name, ..)| name));
}

/// {3} needs one Lotus Petal beside Dimir Aqueduct, not two.
#[test]
fn auto_payment_sacrifices_only_as_many_permanents_as_it_needs() {
    let kept = kept_by_auto_payment(&[], 3, &[DIMIR_AQUEDUCT, LOTUS_PETAL, LOTUS_PETAL]);
    assert_eq!(kept, ["Dimir Aqueduct", "Lotus Petal"]);
}

/// {4} is Dimir Aqueduct and the Lotus Blossom with two petal counters. The one with a single
/// counter stays, although the first one is needed.
#[test]
fn auto_payment_tells_lotus_blossoms_apart_by_their_counters() {
    let lotus_blossom = (
        "Lotus Blossom",
        "Artifact",
        "At the beginning of your upkeep, you may put a petal counter on this artifact.\n{T}, Sacrifice this artifact: Add X mana of any one color, where X is the number of petal counters on this artifact.",
    );
    let on = [lotus_blossom, lotus_blossom, DIMIR_AQUEDUCT];
    let (mut runner, ids, spell) = board(&on, |scenario| witness(scenario, &[], 4));
    for (id, count) in [(ids[0], 2), (ids[1], 1)] {
        let object = runner.state_mut().objects.get_mut(&id).unwrap();
        object
            .counters_mut(Reader::Outside)
            .insert(CounterType::Generic("petal".to_owned()), count);
    }
    let outcome = runner.cast(spell).resolve();
    let state = outcome.state();
    assert_eq!(state.objects[&ids[0]].zone, Zone::Graveyard);
    assert_eq!(state.objects[&ids[1]].zone, Zone::Battlefield);
}

/// Only Lotus Petal makes the green mana of {2}{G}, so it goes and Blood Pet stays.
#[test]
fn auto_payment_keeps_the_sacrifice_that_the_colors_do_not_need() {
    let green = [ManaCostShard::Green];
    let kept = kept_by_auto_payment(&green, 2, &[DIMIR_AQUEDUCT, BLOOD_PET, LOTUS_PETAL]);
    assert_eq!(kept, ["Dimir Aqueduct", "Blood Pet"]);
}

/// Swamp pays Dimir Signet's own cost, and the Signet makes both mana of {2}.
#[test]
fn auto_payment_pays_for_a_signet_before_it_sacrifices_lotus_petal() {
    let kept = kept_by_auto_payment(&[], 2, &[SWAMP, DIMIR_SIGNET, LOTUS_PETAL]);
    assert_eq!(kept, ["Swamp", "Dimir Signet", "Lotus Petal"]);
}

/// Wastes and Dimir Signet make two mana together, because the Signet costs one itself.
/// {3} still needs Lotus Petal.
#[test]
fn auto_payment_still_sacrifices_where_a_source_has_its_own_mana_cost() {
    let kept = kept_by_auto_payment(&[], 3, &[WASTES, DIMIR_SIGNET, LOTUS_PETAL]);
    assert_eq!(kept, ["Wastes", "Dimir Signet"]);
}

/// Swamp and Dimir Aqueduct pay {4} beside Mana Flare. Its triggers are the same with and
/// without Lotus Petal, so they don't stand in the way.
#[test]
fn auto_payment_saves_lotus_petal_beside_mana_flare() {
    let on = [MANA_FLARE, SWAMP, DIMIR_AQUEDUCT, LOTUS_PETAL];
    assert_eq!(kept_by_auto_payment(&[], 4, &on), on.map(|(name, ..)| name));
}

/// Sol Ring and Lotus Petal pay {3}. Dimir Aqueduct could take the place of the Petal, but
/// Manabarbs would deal 1 damage for it.
#[test]
fn auto_payment_does_not_cause_a_trigger_to_save_lotus_petal() {
    let kept = kept_by_auto_payment(&[], 3, &[MANABARBS, SOL_RING, DIMIR_AQUEDUCT, LOTUS_PETAL]);
    assert_eq!(kept, ["Manabarbs", "Sol Ring", "Dimir Aqueduct"]);
}

/// Tinder Wall pays {R}. Azorius Chancery and Celestial Prism could, but Overabundance would deal
/// 1 damage for the land, although its trigger is a mana ability.
#[test]
fn auto_payment_does_not_cause_a_mana_trigger_to_save_tinder_wall() {
    let on = [
        OVERABUNDANCE,
        (
            "Tinder Wall",
            "Creature",
            "Defender\nSacrifice this creature: Add {R}{R}.",
        ),
        ("Azorius Chancery", "Land", "{T}: Add {W}{U}."),
        (
            "Celestial Prism",
            "Artifact",
            "{2}, {T}: Add one mana of any color.",
        ),
    ];
    let (mut runner, ids, spell) =
        board(&on, |scenario| witness(scenario, &[ManaCostShard::Red], 0));
    let outcome = runner.cast(spell).commit();
    assert_eq!(outcome.state().players[0].life, 20);
    assert_eq!(kept(outcome.state(), &ids).len(), 3);
}

/// Korvold draws a card when Lotus Petal is sacrificed, so it isn't saved.
#[test]
fn auto_payment_does_not_lose_a_trigger_to_save_lotus_petal() {
    let korvold = (
        "Korvold, Fae-Cursed King",
        "Creature",
        "Whenever you sacrifice a permanent, put a +1/+1 counter on Korvold and draw a card.",
    );
    let kept = kept_by_auto_payment(&[], 2, &[korvold, DIMIR_AQUEDUCT, LOTUS_PETAL]);
    assert_eq!(kept, ["Korvold, Fae-Cursed King", "Dimir Aqueduct"]);
}

/// Yurlok makes the player lose life for unspent mana, so the payment is main's there.
#[test]
fn auto_payment_saves_nothing_where_unspent_mana_costs_life() {
    let on = [SWAMP, DIMIR_AQUEDUCT, LOTUS_PETAL];
    assert_eq!(kept_by_auto_payment(&[], 2, &on), on.map(|(name, ..)| name));
    let kept = kept_by_auto_payment(&[], 2, &[YURLOK, SWAMP, DIMIR_AQUEDUCT, LOTUS_PETAL]);
    assert_eq!(kept, ["Yurlok of Scorch Thrash", "Swamp", "Dimir Aqueduct"]);
}

/// Peat Bog could take the place of Lotus Petal, but it has only two depletion counters.
/// Gemstone Mine loses its last counter for {1}, and Peat Bog doesn't lose one in its place.
#[test]
fn auto_payment_does_not_spend_a_counter_to_save_a_sacrifice() {
    for (cost, on) in [
        (3, vec![PEAT_BOG, DIMIR_AQUEDUCT, LOTUS_PETAL]),
        (1, vec![PEAT_BOG, GEMSTONE_MINE, LOTUS_PETAL]),
    ] {
        let (mut runner, ids, spell) = board(&on, |scenario| witness(scenario, &[], cost));
        let outcome = runner.cast(spell).resolve();
        let peat_bog = &outcome.state().objects[&ids[0]];
        assert!(!peat_bog.tapped, "{on:?}");
        assert_eq!(
            peat_bog.counters(Reader::Outside).values().sum::<u32>(),
            2,
            "{on:?}"
        );
        assert_eq!(kept(outcome.state(), &ids).len(), 2, "{on:?}");
    }
}

/// Don't Move destroys the next creature that becomes tapped. Lotus Petal is sacrificed, and
/// Gyre Engineer isn't tapped to save it.
#[test]
fn auto_payment_saves_nothing_beside_a_delayed_trigger() {
    let plains = ("Plains", "Land", "{T}: Add {W}.");
    let gyre_engineer = ("Gyre Engineer", "Creature", "{T}: Add {G}{U}.");
    let on = [
        gyre_engineer,
        LOTUS_PETAL,
        plains,
        plains,
        plains,
        plains,
        plains,
    ];
    let mut second = None;
    let (mut runner, ids, dont_move) = board(&on, |scenario| {
        second = Some(witness(scenario, &[], 1));
        let text = "Destroy all tapped creatures. Until your next turn, whenever a creature becomes tapped, destroy it.";
        scenario
            .add_spell_to_hand_from_oracle(P0, "Don't Move", false, text)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::White; 2],
                generic: 3,
            })
            .id()
    });
    runner.cast(dont_move).resolve();
    let outcome = runner.cast(second.unwrap()).resolve();
    assert_eq!(kept(outcome.state(), &ids[..2]), ["Gyre Engineer"]);
}

/// CR 601.2h: Escape exiles the other cards after the mana is made, and the sacrificed Lotus Petal
/// is one of them. So the payment is the one without a saved permanent.
#[test]
fn auto_payment_sacrifices_lotus_petal_where_it_counts_for_escape() {
    let on = [DIMIR_AQUEDUCT, DIMIR_AQUEDUCT, LOTUS_PETAL];
    let (mut runner, ids, robber) = board(&on, |scenario| {
        for _ in 0..5 {
            scenario.add_creature_to_graveyard(P0, "Grizzly Bears", 2, 2);
        }
        scenario
            .add_creature_to_graveyard(P0, "Skyway Robber", 3, 3)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Blue],
                generic: 3,
            })
            .from_oracle_text(
                "Flying\nEscape—{3}{U}, Exile five other cards from your graveyard. (You may cast this card from your graveyard for its escape cost.)",
            )
            .id()
    });
    let card_id = runner.state().objects[&robber].card_id;
    runner
        .act(GameAction::CastSpell {
            object_id: robber,
            card_id,
            targets: vec![],
            payment_mode: CastPaymentMode::Auto,
        })
        .expect("cast with escape");
    let WaitingFor::PayCost { choices, .. } = &runner.state().waiting_for else {
        panic!("got {:?}", runner.state().waiting_for);
    };
    assert!(choices.contains(&ids[2]), "Lotus Petal can be exiled");
}

/// An ability's cost is paid in the same way: {1} of Mind Stone comes from the Aqueduct.
#[test]
fn auto_payment_for_an_ability_keeps_lotus_petal() {
    let (mut runner, ids, _) = board(&[MIND_STONE, DIMIR_AQUEDUCT, LOTUS_PETAL], raise_the_alarm);
    let outcome = runner.activate(ids[0], 1).resolve();
    assert_eq!(
        kept(outcome.state(), &ids),
        ["Dimir Aqueduct", "Lotus Petal"]
    );
}

/// A sacrifice that is itself a cost of the spell is still paid, and Swamp makes the mana.
#[test]
fn auto_payment_leaves_the_sacrifice_that_the_spell_costs() {
    let (mut runner, ids, rites) = board(&[GRIZZLY_BEARS, SWAMP, LOTUS_PETAL], |scenario| {
        let text =
            "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.";
        scenario
            .add_spell_to_hand_from_oracle(P0, "Village Rites", true, text)
            .with_mana_cost(ManaCost::Cost {
                shards: vec![ManaCostShard::Black],
                generic: 0,
            })
            .id()
    });
    let outcome = runner.cast(rites).sacrifice_with(&[ids[0]]).resolve();
    outcome.assert_zone(&[rites], Zone::Graveyard);
    assert_eq!(kept(outcome.state(), &ids), ["Swamp", "Lotus Petal"]);
}

/// `on` at `life`, with a [`witness`] in hand.
fn board_at_low_life(
    life: i32,
    shards: &[ManaCostShard],
    generic: u32,
    on: &[Permanent],
) -> (GameRunner, Vec<ObjectId>, ObjectId) {
    board(on, |scenario| {
        scenario.with_life(P0, life);
        witness(scenario, shards, generic)
    })
}

/// The permanents that stay untapped, and the life that is left, after an automatic payment.
fn paid_at_low_life(
    life: i32,
    shards: &[ManaCostShard],
    generic: u32,
    on: &[Permanent],
) -> (Vec<String>, i32) {
    let (mut runner, ids, spell) = board_at_low_life(life, shards, generic, on);
    let outcome = runner.cast(spell).commit();
    let state = outcome.state();
    let untapped = ids.into_iter().filter(|id| !state.objects[id].tapped);
    let untapped: Vec<_> = untapped.collect();
    (kept(state, &untapped), state.players[0].life)
}

/// CR 704.5a: Automatic payment leaves out the sources that would take the last life.
#[test]
fn auto_payment_leaves_the_last_life() {
    let (tomb, confluence) = (ANCIENT_TOMB, MANA_CONFLUENCE);
    let check = |life, generic, on: &[Permanent], untapped: &[Permanent], left| {
        let (names, life_left) = paid_at_low_life(life, &[], generic, on);
        let untapped: Vec<_> = untapped.iter().map(|(name, ..)| *name).collect();
        assert_eq!(names, untapped, "{{{generic}}} at {life} life");
        assert_eq!(life_left, left, "{{{generic}}} at {life} life");
    };
    // The two Swamps pay as well. At 3 life, the Tomb is tapped as before.
    check(2, 2, &[tomb, SWAMP, SWAMP], &[tomb], 2);
    check(3, 2, &[tomb, SWAMP, SWAMP], &[SWAMP, SWAMP], 1);
    // One of the Tombs is needed.
    check(4, 3, &[tomb, tomb, SWAMP], &[tomb], 2);
    // The source that takes most is left out, unless the others don't pay without it.
    let on = [tomb, confluence, DIMIR_AQUEDUCT];
    check(3, 3, &on, &[tomb], 2);
    check(3, 4, &on, &[confluence], 1);
    // Shivan Reef makes {C} without harm.
    let on = [LLANOWAR_ELVES, SHIVAN_REEF, confluence];
    check(1, 2, &on, &[confluence], 1);
    // Without the Tomb, the first Confluence takes the life that the second one would need.
    let on = [DIMIR_AQUEDUCT, SWAMP, confluence, confluence, tomb];
    check(1, 3, &on, &[confluence, confluence, tomb], 1);
    // Furnace of Rath doubles the damage: the Tomb would take 4 life.
    let on = [tomb, SWAMP, SWAMP, FURNACE_OF_RATH];
    check(4, 2, &on, &[tomb, FURNACE_OF_RATH], 4);
}

/// CR 601.2g-h: Fumarole's 3 life are paid after the mana, so at 5 life the 2 damage of Ancient
/// Tomb would take the last life. At 6 life, the Tomb is tapped as before.
#[test]
fn auto_payment_leaves_the_life_that_the_spell_costs() {
    let text = "As an additional cost to cast this spell, pay 3 life.\nDestroy target creature and target land.";
    let mountain = ("Mountain", "Land", "{T}: Add {R}.");
    let on = [
        ANCIENT_TOMB,
        SWAMP,
        SWAMP,
        SWAMP,
        SWAMP,
        mountain,
        GRIZZLY_BEARS,
    ];
    for (life, tomb_is_tapped, left) in [(5, false, 2), (6, true, 1)] {
        let (mut runner, ids, fumarole) = board(&on, |scenario| {
            scenario.with_life(P0, life);
            scenario
                .add_spell_to_hand_from_oracle(P0, "Fumarole", false, text)
                .with_mana_cost(ManaCost::Cost {
                    shards: vec![ManaCostShard::Black, ManaCostShard::Red],
                    generic: 3,
                })
                .id()
        });
        let cast = runner.cast(fumarole).target_objects(&[ids[6], ids[1]]);
        let outcome = cast.commit();
        let state = outcome.state();
        assert_eq!(state.objects[&ids[0]].tapped, tomb_is_tapped);
        assert_eq!(state.players[0].life, left);
    }
}

/// The last life goes before a Treasure: at 1 life, Mana Confluence and City of Brass, whose
/// damage is a trigger, stay untapped. At 2 life, the Treasures do.
#[test]
fn auto_payment_sacrifices_a_treasure_for_the_last_life() {
    let black = [ManaCostShard::Black];
    for land in [MANA_CONFLUENCE, CITY_OF_BRASS] {
        let on = [land, TREASURE, TREASURE, TREASURE];
        let (untapped, life) = paid_at_low_life(1, &black, 0, &on);
        assert_eq!(untapped, [land.0, "Treasure", "Treasure"]);
        assert_eq!(life, 1);
        let (untapped, _) = paid_at_low_life(2, &black, 0, &on);
        assert_eq!(untapped, ["Treasure"; 3]);
    }
    // Urza's Armor prevents the damage of City of Brass, so the Treasure stays.
    let on = [CITY_OF_BRASS, TREASURE, URZAS_ARMOR];
    let (untapped, _) = paid_at_low_life(1, &black, 0, &on);
    assert_eq!(untapped, ["Treasure", "Urza's Armor"]);
}

/// {2}{B} needs a sacrifice, so the player chooses the Treasures. Until then, nothing taps Mana
/// Confluence at 1 life, and at 2 life it saves a Treasure.
#[test]
fn the_last_life_goes_before_treasures_that_the_player_sacrifices() {
    let on = [MANA_CONFLUENCE, TREASURE, TREASURE, TREASURE];
    for (life, tapped) in [(1, false), (2, true)] {
        let (mut runner, ids, spell) = board_at_low_life(life, &[ManaCostShard::Black], 2, &on);
        let card_id = runner.state().objects[&spell].card_id;
        runner
            .act(GameAction::CastSpell {
                object_id: spell,
                card_id,
                targets: vec![],
                payment_mode: CastPaymentMode::AutoExceptSacrificialMana,
            })
            .expect("the player can cast the spell");
        let state = runner.state();
        let WaitingFor::ManaSourceSelection { options, .. } = &state.waiting_for else {
            panic!(
                "the player chooses a sacrifice, got {:?}",
                state.waiting_for
            );
        };
        assert!(ids[1..]
            .iter()
            .all(|id| options.iter().any(|option| option.source.object_id == *id)));
        assert_eq!(state.objects[&ids[0]].tapped, tapped);
        assert_eq!(state.players[0].life, 1);
    }
}

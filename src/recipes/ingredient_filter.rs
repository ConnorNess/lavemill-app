use super::RecipeCard;
use crate::{
    card_navigation::NavigationLink,
    ui::{CheckboxDropdown, CheckboxOption, Notice, NoticeKind},
    AppView,
};
use dioxus::prelude::*;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

#[derive(PartialEq)]
struct IngredientOption {
    name: String,
    recipe_count: usize,
}

#[component]
pub(super) fn RecipeIngredientFilter(cards: ReadSignal<Vec<RecipeCard>>) -> Element {
    let mut selected = use_signal(BTreeSet::<String>::new);
    let ingredients = use_memo(move || {
        let mut options = BTreeMap::new();
        let recipe_keys: Vec<BTreeSet<String>> = cards
            .read()
            .iter()
            .map(|card| {
                let mut keys = BTreeSet::new();
                for name in &card.ingredient_names {
                    let key = name.trim().to_lowercase();
                    if keys.insert(key.clone()) {
                        let option = options.entry(key).or_insert_with(|| IngredientOption {
                            name: name.clone(),
                            recipe_count: 0,
                        });
                        option.recipe_count += 1;
                    }
                }
                keys
            })
            .collect();
        let mut options: Vec<_> = options.into_iter().collect();
        options.sort_by_key(|(_, option)| Reverse(option.recipe_count));
        (options, recipe_keys)
    });
    let ingredients = ingredients.read();
    let selected_keys = selected.read();
    let cards = cards.read();
    let results: Vec<_> = cards
        .iter()
        .zip(&ingredients.1)
        .filter(|(_, keys)| selected_keys.is_subset(keys))
        .map(|(card, _)| card)
        .collect();

    rsx! {
        if !ingredients.0.is_empty() {
            CheckboxDropdown {
                id: "recipe-ingredient-filter",
                class: "recipe-ingredient-filter",
                label: "Filter by ingredient",
                group_label: "Ingredients",
                clear_label: "Clear ingredients",
                clear_class: "recipe-action recipe-control",
                options: ingredients.0.iter().map(|(key, option)| {
                    let count = option.recipe_count;
                    let noun = if count == 1 { "recipe" } else { "recipes" };
                    CheckboxOption {
                        key: key.clone(),
                        label: option.name.clone(),
                        checked: selected_keys.contains(key),
                        detail: Some(format!("{count} {noun}")),
                    }
                }).collect(),
                on_change: move |(key, checked)| {
                    if checked {
                        selected.write().insert(key);
                    } else {
                        selected.write().remove(&key);
                    }
                },
                on_clear: move |_| selected.write().clear(),
            }
        }
        Notice { kind: NoticeKind::Status, class: "recipe-ingredient-status",
            if results.is_empty() {
                "No recipes contain all selected ingredients."
            }
        }
        if !results.is_empty() {
            ul { class: "recipe-cards",
                for card in results {
                    li { key: "{card.id}",
                        NavigationLink { class: "recipe-card", surface: true, to: AppView::RecipeDetail { id: card.id }, anchor: true, "{card.title}" }
                    }
                }
            }
        }
    }
}

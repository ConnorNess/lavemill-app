use super::RecipeCard;
use crate::{
    card_navigation::NavigationLink,
    ui::{Checkbox, CheckboxStyle},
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
    let selected_count = selected_keys.len();
    let cards = cards.read();
    let results: Vec<_> = cards
        .iter()
        .zip(&ingredients.1)
        .filter(|(_, keys)| selected_keys.is_subset(keys))
        .map(|(card, _)| card)
        .collect();

    rsx! {
        if !ingredients.0.is_empty() {
            details { class: "recipe-ingredient-filter",
                summary { class: "recipe-control",
                    "Filter by ingredient"
                    if selected_count > 0 {
                        " ({selected_count} selected)"
                    }
                }
                fieldset {
                    legend { class: "sr-only", "Ingredients" }
                    div { class: "recipe-ingredient-options",
                        for (key, option) in &ingredients.0 {
                            {
                                let checked = selected_keys.contains(key);
                                let selected_key = key.clone();
                                let count_label = if option.recipe_count == 1 { "recipe" } else { "recipes" };
                                rsx! {
                                    Checkbox { key: "{key}", style: CheckboxStyle::Labelled, checked,
                                        on_change: move |checked| {
                                            if checked {
                                                selected.write().insert(selected_key.clone());
                                            } else {
                                                selected.write().remove(&selected_key);
                                            }
                                        },
                                        span { "{option.name}" }
                                        span { class: "recipe-ingredient-count", "{option.recipe_count} {count_label}" }
                                    }
                                }
                            }
                        }
                    }
                    button {
                        class: "recipe-action recipe-control", r#type: "button",
                        disabled: selected_count == 0,
                        onclick: move |_| selected.write().clear(),
                        "Clear ingredients"
                    }
                }
            }
        }
        div { role: "status",
            if results.is_empty() {
                p { "No recipes contain all selected ingredients." }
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

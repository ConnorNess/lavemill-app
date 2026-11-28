use super::{
    create_recipe, get_recipe, update_recipe, Ingredient, RecipeContents, SaveRecipe, Section, Step,
};
use crate::card_navigation::{replace_page, NavigationLink};
use crate::ui::{
    Button, ButtonStyle, FieldStyle, Heading, HeadingLevel, Notice, NoticeKind, Panel, TextArea,
    TextField,
};
use crate::AppView;
use dioxus::prelude::*;

#[derive(Clone, Default, PartialEq)]
struct EntryFields {
    text: String,
    detail: String,
}

enum EntryChange {
    Text(String),
    Detail(String),
}

impl EntryFields {
    fn update(&mut self, change: EntryChange) {
        match change {
            EntryChange::Text(value) => self.text = value,
            EntryChange::Detail(value) => self.detail = value,
        }
    }
}

struct SectionFields {
    heading: String,
    entries: Ordered<EntryFields>,
}

enum EditorItem {
    Entry(EntryFields),
    Subsection(SectionFields),
}

struct Ordered<T> {
    items: Vec<(usize, T)>,
    next_key: usize,
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_key: 0,
        }
    }
}

impl<T> Ordered<T> {
    fn push(&mut self, value: T) {
        self.items.push((self.next_key, value));
        self.next_key += 1;
    }

    fn get(&self, key: usize) -> Option<&T> {
        self.items
            .iter()
            .find(|(id, _)| *id == key)
            .map(|(_, value)| value)
    }

    fn get_mut(&mut self, key: usize) -> Option<&mut T> {
        self.items
            .iter_mut()
            .find(|(id, _)| *id == key)
            .map(|(_, value)| value)
    }

    fn change(&mut self, key: usize, action: OrderAction) {
        let Some(index) = self.items.iter().position(|(id, _)| *id == key) else {
            return;
        };
        match action {
            OrderAction::Up if index > 0 => self.items.swap(index, index - 1),
            OrderAction::Down if index + 1 < self.items.len() => self.items.swap(index, index + 1),
            OrderAction::Remove => {
                self.items.remove(index);
            }
            _ => {}
        }
    }
}

impl<T> FromIterator<T> for Ordered<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let items: Vec<_> = values.into_iter().enumerate().collect();
        Self {
            next_key: items.len(),
            items,
        }
    }
}

#[derive(Clone, Copy)]
enum OrderAction {
    Up,
    Down,
    Remove,
}

impl SectionFields {
    fn blank() -> Self {
        Self {
            heading: String::new(),
            entries: [EntryFields::default()].into_iter().collect(),
        }
    }
}

fn blank_items() -> Ordered<EditorItem> {
    [EditorItem::Entry(EntryFields::default())]
        .into_iter()
        .collect()
}

fn edit_items<T>(
    sections: Vec<Section<T>>,
    entry: impl Fn(T) -> EntryFields,
) -> Ordered<EditorItem> {
    let mut items = Ordered::default();
    for section in sections {
        let entries = section.entries.into_iter().map(&entry);
        if let Some(heading) = section.heading {
            items.push(EditorItem::Subsection(SectionFields {
                heading,
                entries: entries.collect(),
            }));
        } else {
            for fields in entries {
                items.push(EditorItem::Entry(fields));
            }
        }
    }
    items
}

fn contents<T>(items: &Ordered<EditorItem>, entry: impl Fn(&EntryFields) -> T) -> Vec<Section<T>> {
    let mut sections: Vec<Section<T>> = Vec::new();
    for (_, item) in &items.items {
        match item {
            EditorItem::Entry(fields) => {
                let value = entry(fields);
                match sections.last_mut() {
                    Some(section) if section.heading.is_none() => section.entries.push(value),
                    _ => sections.push(Section {
                        heading: None,
                        entries: vec![value],
                    }),
                }
            }
            EditorItem::Subsection(section) => sections.push(Section {
                heading: Some(section.heading.clone()),
                entries: section
                    .entries
                    .items
                    .iter()
                    .map(|(_, fields)| entry(fields))
                    .collect(),
            }),
        }
    }
    sections
}

#[component]
pub(crate) fn NewRecipe() -> Element {
    rsx! {
        document::Title { "Lavemill · Add recipe" }
        main { id: "main", class: "dashboard interior-page recipes-page", tabindex: "-1",
            "data-navigation-page": "/recipes/new", "data-navigation-parent": "/recipes",
            NavigationLink { class: "recipe-back-link", to: AppView::Recipes {}, "All recipes" }
            header { class: "recipe-heading", Heading { level: HeadingLevel::Page, "Add recipe" } }
            RecipeEditor {}
        }
    }
}

#[component]
pub(crate) fn EditRecipe(id: i64) -> Element {
    rsx! { EditRecipeContent { key: "{id}", id } }
}

#[component]
fn EditRecipeContent(id: i64) -> Element {
    let recipe = use_server_future(move || get_recipe(id))?;
    rsx! {
        document::Title { "Lavemill · Edit recipe" }
        main { id: "main", class: "dashboard interior-page recipes-page", tabindex: "-1",
            "data-navigation-page": "/recipes/{id}/edit", "data-navigation-parent": "/recipes/{id}",
            NavigationLink { class: "recipe-back-link", to: AppView::RecipeDetail { id }, "Back to recipe" }
            header { class: "recipe-heading", Heading { level: HeadingLevel::Page, "Edit recipe" } }
            match recipe.read().as_ref() {
                Some(Ok(Some(recipe))) => rsx! {
                    RecipeEditor { target: EditTarget { id, revision: recipe.revision }, initial: recipe.contents.clone() }
                },
                Some(Ok(None)) => rsx! { p { "Recipe not found." } },
                Some(Err(_)) => rsx! { Notice { kind: NoticeKind::Alert, "Could not load this recipe. Reload to try again." } },
                None => rsx! { p { "Loading recipe…" } },
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct EditTarget {
    id: i64,
    revision: i64,
}

#[component]
fn RecipeEditor(target: Option<EditTarget>, initial: Option<RecipeContents>) -> Element {
    let (mut title, ingredients, steps) = use_hook(|| {
        let (title, ingredients, steps) = match initial {
            Some(recipe) => (
                recipe.title,
                edit_items(recipe.ingredients, |ingredient| EntryFields {
                    text: ingredient.name,
                    detail: ingredient.quantity.unwrap_or_default(),
                }),
                edit_items(recipe.steps, |step| EntryFields {
                    text: step.instructions,
                    detail: step.note.unwrap_or_default(),
                }),
            ),
            None => (String::new(), blank_items(), blank_items()),
        };
        (
            Signal::new(title),
            Signal::new(ingredients),
            Signal::new(steps),
        )
    });
    let mut pending = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut conflict = use_signal(|| false);
    let mut preview_open = use_signal(|| false);
    let navigator = crate::card_navigation::use_navigation();
    use_effect(move || {
        if target.is_some() {
            // Server-rendered textarea value attributes do not initialize the browser value.
            let _ = document::eval(
                r#"
                for (const field of document.querySelectorAll(".recipe-editor textarea[value]")) {
                    if (field.value === "") field.value = field.getAttribute("value");
                }
                "#,
            );
        }
    });
    rsx! {
        form { class: "recipe-editor", onsubmit: move |event| {
            event.prevent_default();
            if pending() {
                return;
            }
            pending.set(true);
            error.set(String::new());
            conflict.set(false);
            preview_open.set(false);
            let draft = RecipeContents {
                title: title(),
                ingredients: contents(&ingredients.read(), |fields| Ingredient {
                    name: fields.text.clone(),
                    quantity: Some(fields.detail.clone()),
                }),
                steps: contents(&steps.read(), |fields| Step {
                    instructions: fields.text.clone(),
                    note: Some(fields.detail.clone()),
                }),
            };
            spawn(async move {
                let result = match target {
                    Some(target) => update_recipe(target.id, target.revision, draft).await,
                    None => create_recipe(draft).await,
                };
                match result {
                    Ok(SaveRecipe::Saved(id)) => { replace_page(navigator, AppView::RecipeDetail { id }).await; }
                    Ok(SaveRecipe::Invalid(message)) => error.set(message),
                    Ok(SaveRecipe::Conflict) => {
                        conflict.set(true);
                        error.set("Someone saved a newer version. Your draft is still here.".into());
                    }
                    Err(_) => error.set("Could not save the recipe. Try again.".into()),
                }
                pending.set(false);
            });
        },
            fieldset { disabled: pending(), class: "recipe-editor-fields",
                TextField { style: FieldStyle::RecipeTitle, id: "recipe-editor-title", label: "Title",
                    required: true, value: title(), oninput: move |event: FormEvent| title.set(event.value()) }
                div { class: "recipe-editor-columns",
                    EditItems { items: ingredients, ingredients: true }
                    EditItems { items: steps, ingredients: false }
                }
                if !error().is_empty() { Notice { kind: NoticeKind::Error, {error()} } }
                if conflict() {
                    if let Some(target) = target {
                        Button {
                            style: ButtonStyle::Secondary,
                            aria_expanded: preview_open(),
                            onclick: move |_| preview_open.toggle(),
                            if preview_open() { "Hide latest recipe" } else { "View latest recipe" }
                        }
                        if preview_open() {
                            LatestRecipe { id: target.id }
                        }
                    }
                }
                Button { style: ButtonStyle::Primary, class: "recipe-control", submit: true, "Save recipe" }
            }
        }
    }
}

#[component]
fn LatestRecipe(id: i64) -> Element {
    let latest = use_server_future(move || get_recipe(id))?;
    rsx! {
        section { aria_label: "Latest saved recipe",
            match latest.read().as_ref() {
                Some(Ok(Some(recipe))) => rsx! {
                    Heading { "{recipe.contents.title}" }
                    super::RecipeMethod { contents: recipe.contents.clone() }
                },
                Some(Ok(None)) => rsx! { p { "This recipe is no longer available." } },
                Some(Err(_)) => rsx! { Notice { kind: NoticeKind::Alert, "Could not load the latest recipe." } },
                None => rsx! { Notice { kind: NoticeKind::Status, "Loading the latest recipe…" } },
            }
        }
    }
}

#[component]
fn EditItems(mut items: Signal<Ordered<EditorItem>>, ingredients: bool) -> Element {
    let draft = items.read();
    let (heading, item_name) = item_labels(ingredients);
    rsx! {
        Panel { class: "recipe-editor-section",
            Heading { "{heading}" }
            for (index, &(key, ref item)) in draft.items.iter().enumerate() {
                match item {
                    EditorItem::Entry(entry) => rsx! {
                        EntryRow {
                            key: "item-{key}",
                            ingredients,
                            entry: entry.clone(),
                            label: format!("{item_name} at position {}", index + 1),
                            index,
                            count: draft.items.len(),
                            update: move |change| {
                                if let Some(EditorItem::Entry(entry)) = items.write().get_mut(key) {
                                    entry.update(change);
                                }
                            },
                            order: move |action| items.write().change(key, action),
                        }
                    },
                    EditorItem::Subsection(_) => rsx! {
                        EditSubsection {
                            key: "item-{key}",
                            items,
                            ingredients,
                            section_key: key,
                            index,
                            count: draft.items.len(),
                        }
                    },
                }
            }
            div { class: "recipe-editor-actions",
                Button { style: ButtonStyle::Secondary, class: "recipe-control",
                    onclick: move |_| items.write().push(EditorItem::Entry(EntryFields::default())),
                    "Add {item_name}"
                }
                Button { style: ButtonStyle::Secondary, class: "recipe-control",
                    onclick: move |_| items.write().push(EditorItem::Subsection(SectionFields::blank())),
                    "Add subsection"
                }
            }
        }
    }
}

fn item_labels(ingredients: bool) -> (&'static str, &'static str) {
    if ingredients {
        ("Ingredients", "ingredient")
    } else {
        ("Steps", "step")
    }
}

fn subsection_mut(items: &mut Ordered<EditorItem>, key: usize) -> Option<&mut SectionFields> {
    match items.get_mut(key)? {
        EditorItem::Subsection(section) => Some(section),
        EditorItem::Entry(_) => None,
    }
}

#[component]
fn EditSubsection(
    mut items: Signal<Ordered<EditorItem>>,
    ingredients: bool,
    section_key: usize,
    index: usize,
    count: usize,
) -> Element {
    let draft = items.read();
    let Some(EditorItem::Subsection(section)) = draft.get(section_key) else {
        return VNode::empty();
    };
    let (heading, item_name) = item_labels(ingredients);
    rsx! {
        fieldset { class: "recipe-editor-subsection surface-panel", aria_label: "{heading} subsection at position {index + 1}",
            div { class: "recipe-editor-row",
                TextField {
                    style: FieldStyle::Recipe,
                    required: true,
                    aria_label: "Subsection name",
                    placeholder: "Subsection name",
                    value: section.heading.clone(),
                    oninput: move |event: FormEvent| {
                        if let Some(section) = subsection_mut(&mut items.write(), section_key) {
                            section.heading = event.value();
                        }
                    },
                }
                OrderButtons {
                    label: format!("{heading} subsection at position {}", index + 1),
                    index,
                    count,
                    change: move |action| items.write().change(section_key, action),
                }
            }
            for (entry_index, &(entry_key, ref entry)) in section.entries.items.iter().enumerate() {
                EntryRow {
                    key: "{entry_key}",
                    ingredients,
                    entry: entry.clone(),
                    label: format!("{item_name} {} in subsection at position {}", entry_index + 1, index + 1),
                    index: entry_index,
                    count: section.entries.items.len(),
                    update: move |change| {
                        if let Some(section) = subsection_mut(&mut items.write(), section_key) {
                            if let Some(entry) = section.entries.get_mut(entry_key) {
                                    entry.update(change);
                                }
                        }
                    },
                    order: move |action| {
                        if let Some(section) = subsection_mut(&mut items.write(), section_key) {
                            section.entries.change(entry_key, action);
                        }
                    },
                }
            }
            Button { style: ButtonStyle::Secondary, class: "recipe-control",
                onclick: move |_| {
                    if let Some(section) = subsection_mut(&mut items.write(), section_key) {
                        section.entries.push(EntryFields::default());
                    }
                },
                "Add {item_name} to subsection"
            }
        }
    }
}

#[component]
fn EntryRow(
    ingredients: bool,
    entry: EntryFields,
    label: String,
    index: usize,
    count: usize,
    update: EventHandler<EntryChange>,
    order: EventHandler<OrderAction>,
) -> Element {
    rsx! {
        div { class: "recipe-editor-row",
            if ingredients {
                div { class: "recipe-editor-ingredient",
                    TextField { style: FieldStyle::Recipe, required: true, aria_label: "Ingredient name", placeholder: "Ingredient name",
                        value: entry.text, oninput: move |event: FormEvent| update.call(EntryChange::Text(event.value())) }
                    TextField { style: FieldStyle::Recipe, aria_label: "Quantity (optional)", placeholder: "Quantity",
                        value: entry.detail, oninput: move |event: FormEvent| update.call(EntryChange::Detail(event.value())) }
                }
            } else {
                div { class: "recipe-editor-step",
                    TextArea { style: FieldStyle::Recipe, required: true, rows: 2, aria_label: "Instructions", placeholder: "Instructions",
                        value: entry.text, oninput: move |event: FormEvent| update.call(EntryChange::Text(event.value())) }
                    TextArea { style: FieldStyle::Recipe, rows: 1, aria_label: "Note (optional)", placeholder: "Note (optional)",
                        value: entry.detail, oninput: move |event: FormEvent| update.call(EntryChange::Detail(event.value())) }
                }
            }
            OrderButtons { label, index, count, change: order }
        }
    }
}

#[component]
fn OrderButtons(
    label: String,
    index: usize,
    count: usize,
    change: EventHandler<OrderAction>,
) -> Element {
    let up = format!("Move {label} up");
    let down = format!("Move {label} down");
    let remove = format!("Remove {label}");
    rsx! {
        div { class: "recipe-order-buttons",
            Button { style: ButtonStyle::Icon, class: "recipe-control recipe-move-up", aria_label: up.clone(), title: up, disabled: index == 0,
                onclick: move |_| change.call(OrderAction::Up), crate::Icon { kind: "chevron-down" } }
            Button { style: ButtonStyle::Icon, class: "recipe-control", aria_label: down.clone(), title: down, disabled: index + 1 == count,
                onclick: move |_| change.call(OrderAction::Down), crate::Icon { kind: "chevron-down" } }
            Button { style: ButtonStyle::Icon, class: "recipe-control", aria_label: remove.clone(), title: remove,
                onclick: move |_| change.call(OrderAction::Remove), crate::Icon { kind: "trash" } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_a_subsection_keeps_its_entries_together() {
        let main = |entries: Vec<&str>| Section {
            heading: None,
            entries: entries.into_iter().map(String::from).collect(),
        };
        let marinade = Section {
            heading: Some("Marinade".into()),
            entries: vec!["Soy sauce".into(), "Garlic puree".into()],
        };
        let saved = vec![
            main(vec!["Pasta", "Chicken breast"]),
            marinade.clone(),
            main(vec!["Salt", "Pepper"]),
        ];
        let mut draft = edit_items(saved.clone(), |name| EntryFields {
            text: name,
            detail: String::new(),
        });
        let ingredient_name = |fields: &EntryFields| fields.text.clone();

        assert_eq!(contents(&draft, ingredient_name), saved);
        let section_key = draft.items[2].0;
        draft.change(section_key, OrderAction::Down);
        assert_eq!(
            contents(&draft, ingredient_name),
            vec![
                main(vec!["Pasta", "Chicken breast", "Salt"]),
                marinade.clone(),
                main(vec!["Pepper"]),
            ]
        );

        let section = subsection_mut(&mut draft, section_key).unwrap();
        let entry_key = section.entries.items[0].0;
        section.entries.change(entry_key, OrderAction::Down);
        section.entries.get_mut(entry_key).unwrap().text = "Tamari".into();
        assert_eq!(
            contents(&draft, ingredient_name)[1].entries,
            ["Garlic puree", "Tamari"]
        );

        let section = subsection_mut(&mut draft, section_key).unwrap();
        section.entries.change(entry_key, OrderAction::Down);
        assert_eq!(section.entries.items[1].0, entry_key);
        section.entries.change(entry_key, OrderAction::Remove);
        section.entries.change(entry_key, OrderAction::Up);
        assert!(section.entries.get_mut(entry_key).is_none());

        draft.change(section_key, OrderAction::Remove);
        assert!(subsection_mut(&mut draft, section_key).is_none());
    }
}

use crate::types::*;
use icu_normalizer::DecomposingNormalizer;
use icu_properties::{CodePointMapData, props::GeneralCategory};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

fn normalized(name: &str) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    DecomposingNormalizer::new_nfd()
        .normalize(name)
        .chars()
        .filter(|&ch| {
            !matches!(
                categories.get(ch),
                GeneralCategory::NonspacingMark
                    | GeneralCategory::EnclosingMark
                    | GeneralCategory::SpacingMark
            )
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Preserve natural ordering even for numbers larger than a machine integer.
fn compare(mut left: &str, mut right: &str) -> Ordering {
    while !left.is_empty() && !right.is_empty() {
        if left.as_bytes()[0].is_ascii_digit() && right.as_bytes()[0].is_ascii_digit() {
            let len = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
            let (a, tail_a) = left.split_at(len(left));
            let (b, tail_b) = right.split_at(len(right));
            let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
            let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
            if !order.is_eq() {
                return order;
            }
            (left, right) = (tail_a, tail_b);
        } else {
            let mut a = left.chars();
            let mut b = right.chars();
            let order = a.next().cmp(&b.next());
            if !order.is_eq() {
                return order;
            }
            (left, right) = (a.as_str(), b.as_str());
        }
    }
    left.len().cmp(&right.len())
}

pub(crate) fn by_name(left: &str, right: &str) -> Ordering {
    compare(&normalized(left), &normalized(right))
}

fn clean_name(name: &str) -> Result<String, String> {
    if name.contains('\0') {
        return Err("Name the group.".into());
    }
    let text: String = name.chars().map(|ch| match ch {
        '\n'|'\r'|'\t' => ' ',
        ch => ch,
    }).filter(|&ch| !ch.is_control() && !matches!(ch,
        '\u{ad}'|'\u{61c}'|'\u{180e}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
        '\u{2060}'..='\u{2064}'|'\u{2066}'..='\u{206f}'|'\u{feff}'|'\u{fff9}'..='\u{fffb}'|
        '\u{e0000}'..='\u{e007f}'
    )).collect();
    let text = text.trim();
    if text.is_empty() {
        Err("Name the group.".into())
    } else {
        Ok(text.to_owned())
    }
}

pub(crate) fn key(computer: &str, group: Option<&str>) -> String {
    match group {
        None => format!("screens/{computer}"),
        Some(id) => format!("screens/{computer}/{id}"),
    }
}

/// Invalid parents and every edge in a cycle become roots. Iterative traversal
/// avoids depth limits, including for a very deeply nested imported collection.
fn tidy(computer: &Computer, groups: &mut Vec<Group>) -> Result<(), String> {
    groups.retain(|group| computer.owns(&group.environment_id));
    let mut index = HashMap::new();
    for (i, group) in groups.iter().enumerate() {
        if !valid_id(&group.id)
            || group.name.trim().is_empty()
            || index.insert(group.id.as_str(), i).is_some()
        {
            return Err(INVALID.into());
        }
    }
    let mut parents: Vec<_> = groups
        .iter()
        .map(|group| {
            let parent = *index.get(group.parent.as_deref()?)?;
            (groups[parent].environment_id == group.environment_id).then_some(parent)
        })
        .collect();
    let mut marks = vec![0u8; groups.len()];
    let mut path = Vec::new();
    for start in 0..groups.len() {
        let mut next = Some(start);
        while let Some(i) = next {
            if marks[i] != 0 {
                if marks[i] == 1 {
                    for &node in path.iter().skip_while(|&&node| node != i) {
                        parents[node] = None;
                    }
                }
                break;
            }
            marks[i] = 1;
            path.push(i);
            next = parents[i];
        }
        for index in path.drain(..) {
            marks[index] = 2;
        }
    }
    for (group, parent) in groups.iter_mut().zip(parents) {
        if parent.is_none() {
            group.parent = None;
        }
    }
    Ok(())
}

fn clean_members(groups: &[Group], screens: &mut [Screen]) {
    let index = groups
        .iter()
        .map(|g| (&g.id, &g.environment_id))
        .collect::<HashMap<_, _>>();
    for screen in screens {
        if screen
            .group
            .as_ref()
            .is_some_and(|id| index.get(id).copied() != Some(&screen.environment_id))
        {
            screen.group = None;
        }
    }
}

impl Shelf {
    pub(crate) fn listed(&mut self, mut list: Listed) -> Result<(), String> {
        let groupable = list.groups.is_some();
        let mut groups = list.groups.take().unwrap_or_default();
        tidy(&self.computer, &mut groups)?;
        list.screens
            .retain(|s| self.computer.owns(&s.environment_id));
        let mut ids = HashSet::new();
        for screen in &list.screens {
            if !valid_id(&screen.id)
                || !valid_id(&screen.conversation_id)
                || screen.revision == 0
                || !ids.insert(&screen.id)
            {
                return Err(INVALID.into());
            }
        }
        clean_members(&groups, &mut list.screens);
        self.groupable = groupable;
        self.groups = groups;
        self.screens = list.screens;
        self.listed = true;
        self.error = None;
        Ok(())
    }

    pub(crate) fn regrouped(&mut self, mut state: Regrouped) -> Result<Option<Group>, String> {
        tidy(&self.computer, &mut state.groups)?;
        if state
            .group
            .as_ref()
            .is_some_and(|g| !state.groups.contains(g))
        {
            return Err(INVALID.into());
        }
        self.groups = state.groups;
        for screen in &mut self.screens {
            screen.group = state.members.remove(&screen.id);
        }
        clean_members(&self.groups, &mut self.screens);
        Ok(state.group)
    }

    pub fn path(&self, group: Option<&str>) -> Vec<&Group> {
        let known = self
            .groups
            .iter()
            .map(|g| (g.id.as_str(), g))
            .collect::<HashMap<_, _>>();
        let mut result = Vec::new();
        let mut next = group;
        let mut seen = HashSet::new();
        while let Some(id) = next
            && let Some(&current) = known.get(id)
        {
            if !seen.insert(id) {
                break;
            }
            result.push(current);
            next = current.parent.as_deref();
        }
        result.reverse();
        result
    }

    pub fn inside(&self, group: Option<&str>, outer: &str) -> bool {
        self.path(group).iter().any(|g| g.id == outer)
    }

    fn owner(&self, item: &Item) -> Option<(&str, Option<&str>)> {
        match item {
            Item::Group(id) => self
                .group(id)
                .map(|g| (g.environment_id.as_str(), g.parent.as_deref())),
            Item::Screen(id) => self
                .screen(id)
                .map(|s| (s.environment_id.as_str(), s.group.as_deref())),
        }
    }

    pub fn accepts(&self, item: &Item, target: Option<&str>) -> bool {
        let Some((place, current)) = self.owner(item) else {
            return false;
        };
        self.available()
            && current != target
            && target.is_none_or(|id| self.group(id).is_some_and(|g| g.environment_id == place))
            && !matches!(item,Item::Group(group) if self.inside(target,group))
    }

    fn children(&self) -> HashMap<Option<&str>, Vec<&Group>> {
        let mut groups: HashMap<_, Vec<_>> = HashMap::new();
        for group in &self.groups {
            groups
                .entry(group.parent.as_deref())
                .or_default()
                .push(group);
        }
        for children in groups.values_mut() {
            children.sort_by(|a, b| by_name(&a.name, &b.name));
        }
        groups
    }

    pub fn destinations(&self, item: &Item) -> Vec<Destination> {
        let Some((environment, current)) = self.owner(item) else {
            return vec![];
        };
        if !self.available() {
            return vec![];
        }
        let mut list = vec![Destination {
            group: None,
            name: self.computer.name.clone(),
            depth: 0,
            current: current.is_none(),
        }];
        let mut groups = self.children();
        let mut todo: Vec<_> = groups
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .rev()
            .map(|g| (g, 1))
            .collect();
        while let Some((group, depth)) = todo.pop() {
            if group.environment_id != environment
                || matches!(item,Item::Group(id) if id==&group.id)
            {
                continue;
            }
            list.push(Destination {
                group: Some(group.id.clone()),
                name: group.name.clone(),
                depth,
                current: current == Some(&group.id),
            });
            if let Some(children) = groups.remove(&Some(group.id.as_str())) {
                todo.extend(children.into_iter().rev().map(|g| (g, depth + 1)));
            }
        }
        list
    }

    /// Validate a mutation against the computer and environment before queuing
    /// it. The owning host performs the final duplicate-name and merge checks.
    pub(crate) fn validate(&self, edit: &mut Edit) -> Result<String, String> {
        if !self.computer.online {
            return Err(OFFLINE.into());
        }
        if self.saving {
            return Err("A screen change is still being saved.".into());
        }
        if !self.groupable && !matches!(edit, Edit::Delete { .. }) {
            return Err("Update Agent Studio on this computer to group screens.".into());
        }
        let environment = match edit {
            Edit::Create {
                name,
                parent,
                environment,
                screen,
            } => {
                *name = clean_name(name)?;
                let mut place = environment.as_deref();
                if let Some(id) = screen {
                    let screen = self.screen(id).ok_or(MISSING)?;
                    if place.is_some_and(|p| p != screen.environment_id) {
                        return Err(WRONG.into());
                    }
                    place = Some(&screen.environment_id);
                    if parent.is_none() {
                        *parent = screen.group.clone();
                    }
                }
                if let Some(id) = parent {
                    let group = self.group(id).ok_or(GONE)?;
                    if place.is_some_and(|p| p != group.environment_id) {
                        return Err(WRONG.into());
                    }
                    place = Some(&group.environment_id);
                }
                let place = place.unwrap_or(&self.computer.environment);
                if !self.computer.owns(place) {
                    return Err(WRONG.into());
                }
                place
            }
            Edit::Rename { group, name } => {
                *name = clean_name(name)?;
                &self.group(group).ok_or(GONE)?.environment_id
            }
            Edit::Move { item, parent } => {
                if !self.accepts(item, parent.as_deref()) {
                    return Err("This item cannot move there.".into());
                }
                self.owner(item).ok_or(MISSING)?.0
            }
            Edit::Ungroup { group } => &self.group(group).ok_or(GONE)?.environment_id,
            Edit::Delete { screen } => &self.screen(screen).ok_or(MISSING)?.environment_id,
        };
        Ok(environment.to_string())
    }

    /// Only locally reversible changes appear optimistically. Return precisely
    /// the old field so rollback never replaces unrelated screen or job state.
    pub(crate) fn preview(&mut self, edit: &Edit) -> Option<Edit> {
        let mut inverse = edit.clone();
        match &mut inverse {
            Edit::Rename { group, name } => {
                let row = self.groups.iter_mut().find(|g| g.id == *group)?;
                std::mem::swap(name, &mut row.name);
            }
            Edit::Move {
                item: Item::Group(id),
                parent,
            } => {
                let row = self.groups.iter_mut().find(|g| g.id == *id)?;
                std::mem::swap(parent, &mut row.parent);
            }
            Edit::Move {
                item: Item::Screen(id),
                parent,
            } => {
                let row = self.screens.iter_mut().find(|s| s.id == *id)?;
                std::mem::swap(parent, &mut row.group);
            }
            _ => return None,
        }
        Some(inverse)
    }

    pub(crate) fn rows(&self, search: &str, folded: &HashSet<String>, output: &mut Vec<Row>) {
        enum Step<'a> {
            Enter(Option<&'a str>, usize, bool),
            Group(&'a Group, usize, bool),
            Screen(&'a Screen, usize, bool),
            Finish(usize),
        }
        let host = &self.computer;
        let row = |kind, id: &str, place: &str, title: &str, depth| Row {
            kind,
            id: id.to_owned(),
            environment: place.to_owned(),
            title: title.to_owned(),
            depth,
            computer: host.id.clone(),
            folded: false,
            running: 0,
            parent: None,
            groupable: self.groupable,
            online: host.online,
        };
        let start = output.len();
        let mut top = row(Kind::Computer, &host.id, &host.environment, &host.name, 0);
        top.folded = search.is_empty() && folded.contains(&key(&host.id, None));
        let skip = top.folded;
        output.push(top);
        if skip {
            return;
        }
        let mut children = self.children();
        let mut held: HashMap<Option<&str>, Vec<_>> = HashMap::new();
        for screen in &self.screens {
            held.entry(screen.group.as_deref())
                .or_default()
                .push(screen);
        }
        let mut todo = vec![Step::Enter(None, 1, search.is_empty())];
        while let Some(step) = todo.pop() {
            match step {
                Step::Enter(parent, depth, show) => {
                    if let Some(screens) = held.remove(&parent) {
                        todo.extend(
                            screens
                                .into_iter()
                                .rev()
                                .map(|s| Step::Screen(s, depth, show)),
                        );
                    }
                    if let Some(groups) = children.remove(&parent) {
                        todo.extend(
                            groups
                                .into_iter()
                                .rev()
                                .map(|g| Step::Group(g, depth, show)),
                        );
                    }
                }
                Step::Group(g, depth, show) => {
                    let named = show || g.name.to_lowercase().contains(search);
                    let mut group = row(Kind::Group, &g.id, &g.environment_id, &g.name, depth);
                    group.parent = g.parent.clone();
                    group.folded =
                        search.is_empty() && folded.contains(&key(&host.id, Some(&g.id)));
                    if !named {
                        todo.push(Step::Finish(output.len()));
                    }
                    if !group.folded {
                        todo.push(Step::Enter(Some(&g.id), depth + 1, named));
                    }
                    output.push(group);
                }
                Step::Screen(s, depth, show) => {
                    if !show
                        && !format!("{} {} {}", s.title, s.description, s.project)
                            .to_lowercase()
                            .contains(search)
                    {
                        continue;
                    }
                    let mut screen = row(Kind::Screen, &s.id, &s.environment_id, &s.title, depth);
                    screen.running = s.running;
                    screen.parent = s.group.clone();
                    output.push(screen);
                }
                Step::Finish(index) => {
                    if output.len() == index + 1 {
                        output.pop();
                    }
                }
            }
        }
        if output.len() == start + 1
            && (!search.is_empty() || (!self.groupable && self.error.is_none() && !self.loading))
        {
            output.pop();
        }
    }
}

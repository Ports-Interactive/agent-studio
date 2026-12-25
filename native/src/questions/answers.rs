//! What the user chose and wrote for the questions of a request, and whether it answers them, by the
//! rules the app holds an answer to (`validAnswer` in src/lib/questions.ts).
use crate::model::{Question, QuestionAnswer, QuestionItem, QuestionValues};
use gpui_kit::SharedString;
use std::collections::BTreeMap;

/// An answer begun, by the question's id: the options chosen of each, and what was written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Begun {
    chosen: BTreeMap<SharedString, Vec<SharedString>>,
    own: BTreeMap<SharedString, SharedString>,
}

/// Text with something in it, which an answer's parts all are.
fn is_filled(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains('\0')
}

impl Begun {
    /// Chooses the option `label` of `question`, or lets go of it. The one of a question that takes
    /// one answer stands for all of it, what was written included.
    pub fn choose(&mut self, question: &QuestionItem, label: &SharedString, on: bool) {
        if !question.multi_select {
            match on {
                true => self.chosen.insert(question.id.clone(), vec![label.clone()]),
                false => self.chosen.remove(&question.id),
            };
            self.own.remove(&question.id);
            return;
        }
        let chosen = self.chosen.entry(question.id.clone()).or_default();
        chosen.retain(|known| known != label);
        if on {
            chosen.push(label.clone());
        }
    }

    /// Takes the user's own words, which stand for an option chosen where one answer is asked for.
    pub fn write(&mut self, question: &QuestionItem, text: SharedString) {
        if !question.multi_select && !text.trim().is_empty() {
            self.chosen.remove(&question.id);
        }
        self.own.insert(question.id.clone(), text);
    }

    pub fn is_chosen(&self, question: &QuestionItem, label: &SharedString) -> bool {
        let chosen = self.chosen.get(&question.id);
        chosen.is_some_and(|chosen| chosen.contains(label))
    }

    /// The user's own words for the question `id`.
    pub fn own(&self, id: &str) -> SharedString {
        self.own.get(id).cloned().unwrap_or_default()
    }

    /// Everything said to `question`, each once: the options in the order they were chosen, then the
    /// user's own words.
    fn values(&self, question: &QuestionItem) -> Vec<SharedString> {
        let mut values = Vec::new();
        for label in self.chosen.get(&question.id).into_iter().flatten() {
            if !values.contains(label) {
                values.push(label.clone());
            }
        }
        let own = self.own(&question.id);
        let own = own.trim();
        if !own.is_empty() && !values.iter().any(|value| value == own) {
            values.push(own.to_owned().into());
        }
        values
    }

    /// Whether `question` has its answer: something, no more than one thing where one is asked for,
    /// and one at most in the user's own words.
    pub fn answers(&self, question: &QuestionItem) -> bool {
        let values = self.values(question);
        let offered = |value: &SharedString| {
            let mut options = question.options.iter();
            options.any(|option| option.label == *value)
        };
        !values.is_empty()
            && values.iter().all(|value| is_filled(value))
            && (question.multi_select || values.len() == 1)
            && values.iter().filter(|value| !offered(value)).count() <= 1
    }

    /// Whether every question of `request` has its answer.
    pub fn answers_all(&self, request: &Question) -> bool {
        request
            .questions
            .iter()
            .all(|question| self.answers(question))
    }

    pub fn answer(&self, request: &Question) -> QuestionAnswer {
        self.told(request, |question| self.values(question))
    }

    fn told(
        &self,
        request: &Question,
        values: impl Fn(&QuestionItem) -> Vec<SharedString>,
    ) -> QuestionAnswer {
        let answers = request.questions.iter().map(|question| QuestionValues {
            id: question.id.clone(),
            values: values(question),
        });
        QuestionAnswer {
            request_id: request.id.clone(),
            answers: answers.collect(),
            skipped: false,
        }
    }

    /// The answer that leaves to the agent what has none yet. One that asked without waiting goes on by
    /// itself, and hears nothing where nothing was chosen.
    pub fn left(&self, request: &Question) -> QuestionAnswer {
        let answered = request
            .questions
            .iter()
            .any(|question| self.answers(question));
        if request.nonblocking == Some(true) && !answered {
            return QuestionAnswer {
                request_id: request.id.clone(),
                answers: Vec::new(),
                skipped: true,
            };
        }
        self.told(request, |question| match self.answers(question) {
            true => self.values(question),
            false => vec![UP_TO_YOU.into()],
        })
    }

    /// The answer with `words` written in the message box: they answer whatever has no answer yet, or else
    /// stand beside that of the question at `at`.
    pub fn with(&self, request: &Question, at: usize, words: &str) -> QuestionAnswer {
        let ready = self.answers_all(request);
        let now = request
            .questions
            .get(at)
            .map(|question| question.id.clone());
        self.told(request, |question| {
            let mut values = self.values(question);
            if !self.answers(question) {
                return vec![words.to_owned().into()];
            }
            if !ready || now.as_ref() != Some(&question.id) {
                return values;
            }
            let own =
                |value: &SharedString| !question.options.iter().any(|own| own.label == *value);
            let beside = match question.multi_select {
                false => Some(0),
                true => values.iter().position(own),
            };
            match beside.and_then(|beside| values.get_mut(beside)) {
                Some(value) => *value = format!("{value}, and: {words}").into(),
                None => values.push(words.to_owned().into()),
            }
            values
        })
    }
}

/// What is said to a question the agent decides by itself.
const UP_TO_YOU: &str = "Up to you";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(multi_select: bool) -> Question {
        serde_json::from_value(json!({
            "id": "request", "revision": 1, "status": "pending",
            "questions": [{
                "id": "format", "header": "Format", "question": "How should I format this?",
                "multiSelect": multi_select,
                "options": [
                    { "label": "Brief", "description": "A short summary" },
                    { "label": "Detailed", "description": "Every step" },
                ],
            }],
        }))
        .unwrap()
    }

    fn values(begun: &Begun, request: &Question) -> Vec<String> {
        let answer = begun.answer(request);
        let values = answer.answers[0].values.iter();
        values.map(|value| value.to_string()).collect()
    }

    #[test]
    fn one_answer_is_an_option_or_the_users_own_words() {
        let request = request(false);
        let question = &request.questions[0];
        let mut begun = Begun::default();
        assert!(
            !begun.answers_all(&request),
            "nothing is an answer by itself"
        );
        begun.choose(question, &"Brief".into(), true);
        begun.choose(question, &"Detailed".into(), true);
        assert_eq!(values(&begun, &request), ["Detailed"]);
        begun.write(question, "  My own way ".into());
        assert_eq!(values(&begun, &request), ["My own way"]);
        assert!(!begun.is_chosen(question, &"Detailed".into()));
        assert!(begun.answers_all(&request));
        // Blank words neither answer it nor take a choice back.
        begun.choose(question, &"Brief".into(), true);
        assert_eq!(begun.own("format"), "");
        begun.write(question, "  ".into());
        assert_eq!(values(&begun, &request), ["Brief"]);
        begun.write(question, "Brief".into());
        assert_eq!(values(&begun, &request), ["Brief"]);
        // Pressed again it is let go of.
        begun.choose(question, &"Brief".into(), false);
        assert!(!begun.answers_all(&request));
    }

    fn two(nonblocking: bool) -> Question {
        let mut request = request(false);
        request.nonblocking = nonblocking.then_some(true);
        let another = QuestionItem {
            id: "depth".into(),
            question: "How deep?".into(),
            multi_select: true,
            ..request.questions[0].clone()
        };
        request.questions.push(another);
        request
    }

    fn all(answer: &QuestionAnswer) -> Vec<Vec<String>> {
        let answers = answer.answers.iter();
        let said =
            |values: &QuestionValues| values.values.iter().map(ToString::to_string).collect();
        answers.map(said).collect()
    }

    #[test]
    fn what_has_no_answer_is_left_to_the_agent() {
        let request = two(false);
        let mut begun = Begun::default();
        assert_eq!(all(&begun.left(&request)), [["Up to you"], ["Up to you"]]);
        begun.choose(&request.questions[0], &"Brief".into(), true);
        assert_eq!(all(&begun.left(&request)), [["Brief"], ["Up to you"]]);
        // One that did not wait hears nothing of what nobody answered.
        assert!(Begun::default().left(&two(true)).skipped);
        assert!(!begun.left(&two(true)).skipped);
    }

    #[test]
    fn words_of_the_message_box_answer_what_is_open_or_stand_beside_an_answer() {
        let request = two(false);
        let mut begun = Begun::default();
        assert_eq!(all(&begun.with(&request, 0, "Mine")), [["Mine"], ["Mine"]]);
        begun.choose(&request.questions[0], &"Brief".into(), true);
        assert_eq!(all(&begun.with(&request, 0, "Mine")), [["Brief"], ["Mine"]]);
        begun.choose(&request.questions[1], &"Detailed".into(), true);
        let first = begun.with(&request, 0, "with a table");
        assert_eq!(all(&first), [["Brief, and: with a table"], ["Detailed"]]);
        let second = all(&begun.with(&request, 1, "a table"));
        assert_eq!(second[1], ["Detailed", "a table"]);
        begun.write(&request.questions[1], "Pictures".into());
        let second = all(&begun.with(&request, 1, "a table"));
        assert_eq!(second[1], ["Detailed", "Pictures, and: a table"]);
    }

    #[test]
    fn several_answers_keep_the_order_they_were_chosen_in() {
        let request = request(true);
        let question = &request.questions[0];
        let mut begun = Begun::default();
        begun.choose(question, &"Detailed".into(), true);
        begun.choose(question, &"Brief".into(), true);
        begun.write(question, "And a table".into());
        assert_eq!(
            values(&begun, &request),
            ["Detailed", "Brief", "And a table"]
        );
        assert!(begun.answers_all(&request));
        begun.choose(question, &"Detailed".into(), false);
        assert_eq!(values(&begun, &request), ["Brief", "And a table"]);
        // An option of its own words is said once.
        begun.write(question, "Brief".into());
        assert_eq!(values(&begun, &request), ["Brief"]);
    }

    /// The app takes what the form sends, and refuses what the form holds back.
    #[test]
    fn an_answer_is_what_the_app_reads() {
        let request = request(false);
        let mut begun = Begun::default();
        begun.write(&request.questions[0], "Text".into());
        let mut asked = request.clone();
        asked.nonblocking = Some(true);
        for answer in [begun.answer(&request), Begun::default().left(&asked)] {
            let sent = serde_json::to_value(answer).unwrap();
            let read: agent_studio_core::providers::questions::Answer =
                serde_json::from_value(sent.clone()).unwrap();
            assert_eq!(serde_json::to_value(read).unwrap(), sent);
        }
    }
}

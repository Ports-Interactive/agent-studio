//! Ready-made workflows are ordinary editable definitions. Scripts are data, and are never
//! interpreted here. Only the configured Command and Watch job service executes them.
use crate::*;
use serde_json::{Value, json};
pub const PRESETS: &[(&str, &str)] = &[("reviews", "Review requests")];
pub const REVIEWS_SCRIPT: &str = r###"# Pull requests waiting for your review: those you are asked to review, and those you reviewed
# that changed since (new commits, or comments and replies from people after your latest). A
# version changes with new commits and with their new comments. It prints one JSON list, and a
# failed gh call fails the whole look, so a partial answer never drops a pull request.
set -e
query='query($q: String!, $endCursor: String) {
  viewer { login }
  search(query: $q, type: ISSUE, first: 50, after: $endCursor) {
    pageInfo { hasNextPage endCursor }
    nodes {
      ... on PullRequest {
        url number title isDraft headRefOid
        repository { nameWithOwner }
        author { login }
        reviewRequests(first: 100) { nodes { requestedReviewer { ... on User { login } } } }
        comments(last: 100) { nodes { createdAt author { __typename login } } }
        reviews(last: 100) { nodes { submittedAt author { login } commit { oid } } }
        reviewThreads(last: 100) { nodes { comments(last: 1) { nodes { createdAt author { __typename login } } } } }
      }
    }
  }
}'
pick='.data.viewer.login as $me | .data.search.nodes[] | select(.url != null)
  | [.comments.nodes[], .reviewThreads.nodes[].comments.nodes[]] as $said
  | ([$said[] | select(.author.login == $me) | .createdAt]
      + [.reviews.nodes[] | select(.author.login == $me) | .submittedAt // ""] | max // "") as $mine
  | ([$said[] | select(.author != null and .author.login != $me and .author.__typename != "Bot")
      | .createdAt] | max // "") as $theirs
  | ([.reviews.nodes[] | select(.author.login == $me)] | last) as $review
  | ([.reviewRequests.nodes[].requestedReviewer.login] | index($me) != null) as $requested
  | select($requested or ($review != null and $review.commit.oid != .headRefOid) or $theirs > $mine)
  | {url, number, title, draft: .isDraft, repository: .repository.nameWithOwner,
     author: .author.login, head: .headRefOid, requested: $requested,
     reviewed: ($review.commit.oid // ""), version: "\(.headRefOid) \($theirs)"}'
lines=$(mktemp)
trap 'rm -f "$lines"' EXIT
for wanted in review-requested:@me reviewed-by:@me; do
  gh api graphql --paginate -f q="is:pr is:open archived:false -author:@me $wanted" \
    -f query="$query" --jq "$pick" >> "$lines"
done
printf '[%s]\n' "$(paste -sd, "$lines")""###;
const REVIEW_PROMPT: &str = r###"A pull request you review on GitHub needs you: {{trigger.json.url}}
{{trigger.json.repository}} #{{trigger.json.number}} by {{trigger.json.author}}: {{trigger.json.title}}
Head commit {{trigger.json.head}}; the commit your last review covered: {{trigger.json.reviewed}}. Requested now: {{trigger.json.requested}}.

Use the GitHub CLI (gh). Read what changed since your last pass in this chat: new commits, and new comments and replies from other people. The first time, read the whole pull request, cloning the repository into this chat's folder when its code around the change matters. Review the change for correctness first, then for anything else worth raising.

Draft what to post, but post nothing yet: comments on lines, replies to the threads that ask you something, and a summary with your verdict (approve, comment or request changes). Show the draft in full. When nothing needs a response from me, reply with exactly: Nothing to post."###;
const POST_PROMPT: &str = r###"Approved. Post what you drafted now with gh, as one review with its line comments and verdict, and the replies in their threads. Give the review the commit your draft covers as its commit_id, even when the pull request moved on since, so its comments land on the lines you meant and the next pass starts from there. Then reply with what you posted."###;
pub fn preset_definition(
    id: &str,
    actor: Value,
    now: u64,
    timezone: &str,
) -> Result<WorkflowDefinition, String> {
    if id != "reviews" {
        return Err("Unknown workflow preset.".into());
    }
    let mut def = new_definition("Review requests", actor, now)?;
    def.description =
        "Reviews the pull requests waiting for you on GitHub and follows them up as they change."
            .into();
    def.graph.nodes.clear();
    for (kind, key, title, config) in [
        (
            "start",
            "prs",
            "Pull requests to review",
            json!({
                "trigger":"watch","watch":{"shell":"bash","script":REVIEWS_SCRIPT,"timeout":0,"every":5,"unit":"minutes","id":"url","version":"version","initial":true},
                "overlap":"skip","hours":{"days":[1,2,3,4,5],"from":"08:00","to":"20:00","timezone":timezone}
            }),
        ),
        (
            "agent",
            "review",
            "Review",
            json!({"prompt":REVIEW_PROMPT,"chatKey":"{{trigger.id}}","title":"#{{trigger.json.number}} {{trigger.json.title}}"}),
        ),
        (
            "condition",
            "needed",
            "Anything to post?",
            json!({"left":"{{review.output}}","op":"notContains","right":"Nothing to post","ignoreCase":true}),
        ),
        (
            "confirm",
            "approve",
            "Post it?",
            json!({"header":"Review","question":"Post your review of {{trigger.json.repository}} #{{trigger.json.number}}?","approve":"Post","reject":"Skip"}),
        ),
        (
            "message",
            "post",
            "Post the review",
            json!({"target":"step","step":"review","text":POST_PROMPT,"mode":"next","wait":true}),
        ),
    ] {
        // Single column, 96 px cards + the original 64 px vertical gap.
        let position = Point {
            x: 0.0,
            y: def.graph.nodes.len() as f64 * 160.0,
        };
        let mut node = new_node(kind, position, &def.graph)?;
        node.key = key.into();
        node.title = title.into();
        node.config = node_config(kind, &config)?;
        def.graph.nodes.push(node);
    }
    for (edge, port) in def
        .graph
        .nodes
        .windows(2)
        .zip(["out", "out", "true", "approved"])
    {
        def.graph.edges.push(WorkflowEdge {
            id: format!("e-{}", edge[1].key),
            source: edge[0].id.clone(),
            source_port: port.into(),
            target: edge[1].id.clone(),
        });
    }
    def.validate()?;
    Ok(def)
}

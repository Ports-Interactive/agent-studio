//! Exercise the Claude stream-json turn loop with a controlled child: in-band interrupt,
//! a second turn on the same process, and the kill fallback when no result arrives.
#![cfg(windows)]
use super::*;
use crate::providers::questions::Questions;
use std::process::Stdio;

const FIXTURE: &str = r#"
$ErrorActionPreference = 'Stop'
$turn = 0
# Like the real CLI, results report a running cost total, which a resumed session takes up from
# the one its last CLI saved, with each result's own part beside it.
$total = 0d
$part = ''
$saved = Join-Path (Split-Path $PSCommandPath) 'saved-cost'
if (Test-Path -LiteralPath $saved) {
    $total = [decimal](Get-Content -LiteralPath $saved)
    $part = ',"model_usage_since_last_result":{"fixture-model":{"costUSD":0.001}}'
}
function Cost([decimal]$amount) {
    $script:total += $amount
    return $script:total.ToString([Globalization.CultureInfo]::InvariantCulture)
}
$open = $false
$agent = $false
$late = $false
# Whether a finished agent's report waits in the CLI's queue, and the run the open turn reports.
$queued = $false
$origin = ''
# Claude Code says when it is idle: once nothing is queued for it.
$idle = '{"type":"system","subtype":"session_state_changed","state":"idle"}'
$reported = ',"origin":{"kind":"task-notification","producer":"session-task","runId":"run-reviewer"}'
# The callbacks the host registered for compactions, which the CLI calls together after each
# summary, keeping their answers in order.
$compactHooks = @()
# A /compact just completed, after which the host asks what the context holds now.
$compacted = $false
# What a sub-agent in the background reports once the CLI has taken what its host adds.
$reports = $false
function Init {
    [Console]::WriteLine('{"type":"system","subtype":"init","capabilities":["msg_lifecycle_v1"],"session_id":"' + $env:STUDIO_TEST_SESSION + '","parent_tool_use_id":null}')
}
# What its host wrote, for a test that may read it at any moment: Add-Content, where one does, fails or keeps it out.
function Logs($line) { [IO.File]::AppendAllText($settingsLog, $line + "`n") }
function Waits($file) {
    $path = Join-Path (Split-Path $PSCommandPath) $file
    while (-not (Test-Path -LiteralPath $path)) { Start-Sleep -Milliseconds 10 }
}
# What a call or the end of a sub-agent, or of its agent's own, asks the host.
function Asked($id, $kind, $of) {
    $callback = @($hooks.$kind)[0].hookCallbackIds[0]
    [Console]::WriteLine('{"type":"control_request","request_id":"' + $id + '","request":{"subtype":"hook_callback","callback_id":"' + $callback + '","input":{' + $of + '"hook_event_name":"' + $kind + '","tool_name":"Bash"}}}')
    Logs ([Console]::ReadLine())
}
function Stands($id, $state) { [Console]::WriteLine('{"type":"command_lifecycle","command_uuid":"' + $id + '","state":"' + $state + '"}') }
function Replays($id) { [Console]::WriteLine('{"type":"user","uuid":"' + $id + '","parent_tool_use_id":null,"isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Replayed"}]}}') }
# The turn in which the CLI takes what its host adds, as Claude Code 2.1.358 has it, once this file is there: all of
# it in one, each but the last ahead of that.
function Takes($ids) {
    Waits 'takes'
    foreach ($id in $ids) {
        if ($id -ne @($ids)[-1]) { Replays $id }
        Stands $id 'started'
    }
    Init
    Replays @($ids)[-1]
    [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}')
    foreach ($id in $ids) { Stands $id 'completed' }
}
function Ends { [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"reader","tool_use_id":"read","status":"completed","summary":"Read a half."}') }
function Reports {
    Init
    [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"report","content":[{"type":"text","text":"It read a half, as you asked it."}]}}')
    [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"It read a half, as you asked it.","usage":{"input_tokens":5,"output_tokens":1},"origin":{"kind":"task-notification"}}')
}
function CompactHook {
    $n = 0
    foreach ($id in $script:compactHooks) {
        [Console]::WriteLine('{"type":"control_request","request_id":"compact-hook-' + $n + '","request":{"subtype":"hook_callback","callback_id":"' + $id + '","input":{"hook_event_name":"SessionStart","source":"compact","session_id":"' + $env:STUDIO_TEST_SESSION + '"},"tool_use_id":null}}')
        $n += 1
    }
    foreach ($id in $script:compactHooks) { Logs ([Console]::ReadLine()) }
}
while ($null -ne ($line = [Console]::ReadLine())) {
    $value = $line | ConvertFrom-Json
    $settingsLog = Join-Path (Split-Path $PSCommandPath) 'settings.jsonl'
    Logs $line
    if ($value.type -eq 'control_request' -and $value.request.subtype -in @('set_model', 'set_max_thinking_tokens')) {
        # Unrelated, stale and child responses must not release the next prompt.
        [Console]::WriteLine('{"type":"control_response","response":{"subtype":"error","request_id":"foreign","error":"PRIVATE"}}')
        [Console]::WriteLine('{"type":"result","subtype":"success","num_turns":1,"result":"STALE"}')
        $modeFile = Join-Path (Split-Path $PSCommandPath) 'settings-mode'
        $mode = if (Test-Path -LiteralPath $modeFile) { Get-Content -LiteralPath $modeFile } else { '' }
        if ($mode -eq 'exit') { exit 1 }
        if ($mode -eq 'hang') { continue }
        $status = if ($mode -eq 'reject' -or ($mode -eq 'partial' -and $value.request.subtype -eq 'set_max_thinking_tokens')) { 'error' } else { 'success' }
        $applied = '{"type":"control_response","response":{"subtype":"' + $status + '","request_id":"' + $value.request_id + '","error":"PRIVATE"}}'
        $hookFile = Join-Path (Split-Path $PSCommandPath) 'settings-hook'
        if (Test-Path -LiteralPath $hookFile) {
            # A sub-agent at work for the reply before is done with a call just then or before that, or about to end.
            $asks = '{"type":"control_request","request_id":"meanwhile","request":{"subtype":"hook_callback","callback_id":"studio-pc-messages","input":{"agent_id":"reader","hook_event_name":"' + (Get-Content -LiteralPath $hookFile) + '"}}}'
            $just = Test-Path -LiteralPath (Join-Path (Split-Path $PSCommandPath) 'settings-just-then')
            [Console]::WriteLine($(if ($just) { $asks + "`n" + $applied } else { $asks }))
            Logs ([Console]::ReadLine())
            if ($just) { continue }
            Start-Sleep -Milliseconds 300
        }
        [Console]::WriteLine($applied)
        continue
    }
    if ($value.type -eq 'control_request' -and $value.request.subtype -eq 'initialize') {
        foreach ($matcher in @($value.request.hooks.SessionStart)) {
            if ($matcher.matcher -eq 'compact') { $compactHooks = @($matcher.hookCallbackIds) }
        }
        # The gate the host runs before commands while a chat reserves the computer.
        $gateHooks = @()
        $hooks = $value.request.hooks
        foreach ($matcher in @($value.request.hooks.PreToolUse)) {
            if ($matcher) { $gateHooks += @($matcher.hookCallbackIds) }
        }
        [Console]::WriteLine('{"type":"control_response","response":{"subtype":"success","request_id":"' + $value.request_id + '"}}')
        continue
    }
    if ($value.type -eq 'control_request' -and $value.request.subtype -eq 'get_context_usage' -and $compacted) {
        # What the context holds after a compaction, as the CLI counts it from its own state: the
        # summary with the system prompt, tools and memory, more than the boundary's post_tokens.
        $compacted = $false
        [Console]::WriteLine('{"type":"control_response","response":{"subtype":"success","request_id":"' + $value.request_id + '","response":{"model":"fixture-model","totalTokens":21130,"rawMaxTokens":400000,"maxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment","apiUsage":null}}}')
        continue
    }
    if ($value.type -eq 'control_request' -and $value.request.subtype -eq 'stop_task') {
        [Console]::WriteLine('{"type":"system","subtype":"task_updated","task_id":"' + $value.request.task_id + '","patch":{"status":"killed"}}')
        [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"' + $value.request.task_id + '","status":"stopped"}')
        [Console]::WriteLine('{"type":"control_response","response":{"subtype":"success","request_id":"' + $value.request_id + '","response":{}}}')
        continue
    }
    if ($value.type -eq 'control_request' -and $value.request.subtype -eq 'interrupt') {
        # A turn that a second interrupt never ends.
        if ($origin -and $mode -eq 'Unread stop stuck') { continue }
        [Console]::WriteLine('{"type":"control_response","response":{"subtype":"success","request_id":"' + $value.request_id + '"}}')
        if ($open -and $env:STUDIO_TEST_SILENT_INTERRUPT -ne 'true') {
            [Console]::WriteLine('{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":1,"result":""' + $origin + '}')
        }
        $open = $false
        if ($origin) { [Console]::WriteLine($idle) }
        $origin = ''
        if ($queued) {
            # The report still queued begins a turn at once, which only another interrupt ends.
            $queued = $false
            Init
            $origin = $reported
            $open = $true
        }
        continue
    }
    if ($value.type -eq 'user') {
        if ($open -and $value.uuid) {
            if ($value.message.content[0].text -ne 'Race completion') { [Console]::WriteLine($line) }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"STEERED"}')
            continue
        }
        if ($value.shouldQuery -eq $false) {
            if (-not $value.uuid) {
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}')
                continue
            }
            Stands $value.uuid 'queued'
            if ($mode -eq 'Told while it reports') { Ends; Reports }
            Takes $value.uuid
            if ($reports) { $reports = $false; Ends; Reports }
            continue
        }
        $turn += 1
        if ($value.message.content[0].text -like '/compact*') {
            [Console]::WriteLine('{"type":"system","subtype":"status","status":"compacting"}')
            if ($value.message.content[0].text -ne '/compact missing') {
                [Console]::WriteLine('{"type":"system","subtype":"compact_boundary","uuid":"boundary","compact_metadata":{"trigger":"manual","pre_tokens":90000,"post_tokens":5000}}')
                CompactHook
                $compacted = $true
            }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}')
            continue
        }
        $mode = $value.message.content[0].text
        if ($late) {
            # The agent reports just as a message goes out, which the CLI takes once that turn ended.
            $late = $false
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"agent-task","tool_use_id":"agent-call","status":"completed","summary":"Research done"}')
            Init
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"plan","content":[{"type":"text","text":"The plan is ready."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"The plan is ready.","usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + ',"origin":{"kind":"task-notification"}}')
        }
        if ($mode -like 'Stale*') {
            # A resumed session whose earlier CLI ended with a command still running reports it
            # stopped and ends that notice's turn before it takes the message.
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"old-shell","tool_use_id":"old-call","status":"stopped","summary":"Background shell command didn''t finish before the previous session ended"}')
            Init
            if ($mode -ne 'Stale') {
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"notice","model":"fixture-model","content":[{"type":"text","text":"The old build stopped."}],"usage":{"input_tokens":3,"output_tokens":1}}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"The old build stopped.","usage":{"input_tokens":3,"output_tokens":1}}')
            } else {
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":""}')
            }
            if ($mode -eq 'Stale and gone') { exit 1 }
        }
        Init
        if ($value.uuid) {
            # Like --replay-user-messages, the CLI replays the human message it takes.
            [Console]::WriteLine('{"type":"user","uuid":"' + $value.uuid + '","parent_tool_use_id":null,"isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Replayed"}]}}')
        }
        if ($mode -eq 'Begins and gone') {
            [Console]::WriteLine('{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"begins"}}}')
            exit 1
        }
        if ($mode -eq 'Limit') {
            # The API refuses a request at the account's limit: the CLI answers with a synthetic
            # message of its own and ends the turn with an error result.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"msg-work","model":"fixture-model","content":[{"type":"text","text":"Reading the generator."}],"usage":{"input_tokens":40,"cache_read_input_tokens":60,"output_tokens":2}}}')
            [Console]::WriteLine('{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1759254600,"rateLimitType":"five_hour"},"uuid":"limit-event","session_id":"' + $env:STUDIO_TEST_SESSION + '"}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"error":"rate_limit","is_api_error_message":true,"message":{"id":"b5b9d6d0-8fe4-4efb-a83a-4c65d0b3ef48","model":"<synthetic>","role":"assistant","usage":{"input_tokens":0,"output_tokens":0},"content":[{"type":"text","text":"You''ve hit your session limit \u00b7 resets 1:50pm (America/Sao_Paulo)"}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":true,"num_turns":2,"result":"You''ve hit your session limit \u00b7 resets 1:50pm (America/Sao_Paulo)","usage":{"input_tokens":40,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            continue
        }
        if ($mode -eq 'Window') {
            # As a request begins, the host asks where the CLI compacts by itself, which the CLI
            # answers from its own state while the request goes on.
            [Console]::WriteLine('{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"msg-window","model":"fixture-model","usage":{"input_tokens":30,"cache_read_input_tokens":90000}}}}')
            $question = [Console]::ReadLine()
            Logs $question
            $question = $question | ConvertFrom-Json
            [Console]::WriteLine('{"type":"control_response","response":{"subtype":"success","request_id":"' + $question.request_id + '","response":{"model":"fixture-model","rawMaxTokens":400000,"maxTokens":400000,"autoCompactThreshold":367000,"isAutoCompactEnabled":true,"autocompactSource":"experiment"}}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"msg-window","model":"fixture-model","content":[{"type":"text","text":"Measured"}],"usage":{"input_tokens":30,"cache_read_input_tokens":90000,"output_tokens":2}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Measured","usage":{"input_tokens":30,"cache_read_input_tokens":90000,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + ',"modelUsage":{"fixture-model":{"contextWindow":1000000}}}')
            continue
        }
        if ($mode -eq 'Compacting') {
            # The context fills up mid-reply: the CLI compacts it and goes on with the summary.
            [Console]::WriteLine('{"type":"system","subtype":"status","status":"compacting"}')
            [Console]::WriteLine('{"type":"system","subtype":"compact_boundary","uuid":"auto-boundary","compact_metadata":{"trigger":"auto","pre_tokens":967000,"post_tokens":14000}}')
            CompactHook
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"after","model":"fixture-model","content":[{"type":"text","text":"Compacted and done."}],"usage":{"input_tokens":3,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Compacted and done.","usage":{"input_tokens":3,"output_tokens":1}}')
            continue
        }
        if ($mode -eq 'Refused') {
            # Safety checks ask for a person under any mode; approved plan decisions change it.
            foreach ($next in @('', 'plan', 'bypassPermissions')) {
                if ($next) { [Console]::WriteLine('{"type":"system","subtype":"status","permissionMode":"' + $next + '"}') }
                [Console]::WriteLine('{"type":"control_request","request_id":"ask' + $next + '","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"call","input":{},"decision_reason":"Dangerous rm operation","decision_reason_type":"safetyCheck"}}')
                Logs ([Console]::ReadLine())
            }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Done","usage":{"input_tokens":1,"output_tokens":1}}')
            continue
        }
        if ($mode -eq 'Gated') {
            # A build passes the gate first, then the model waits for the computer with pc_wait,
            # whose answer comes once the chat measuring with it releases it.
            foreach ($id in $gateHooks) {
                [Console]::WriteLine('{"type":"control_request","request_id":"gate-1","request":{"subtype":"hook_callback","callback_id":"' + $id + '","input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo build"},"tool_use_id":"call-1"},"tool_use_id":"call-1"}}')
                Logs ([Console]::ReadLine())
            }
            [Console]::WriteLine('{"type":"control_request","request_id":"wait-1","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"pc_wait","arguments":{}}}}}')
            Logs ([Console]::ReadLine())
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"built","model":"fixture-model","content":[{"type":"text","text":"Built after the benchmark."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Built after the benchmark.","usage":{"input_tokens":1,"output_tokens":1}}')
            continue
        }
        if ($mode -eq 'Told') {
            # A sub-agent its agent waits for makes a call, and asks as it is about to end, twice.
            function Said($id, $text) {
                [Console]::WriteLine('{"type":"assistant","uuid":"' + $id + '","parent_tool_use_id":"read","message":{"id":"' + $id + '","model":"fixture-model","content":[{"type":"text","text":"' + $text + '"}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            }
            $own = '"agent_id":"reader",'
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"starts","model":"fixture-model","content":[{"type":"tool_use","id":"read","name":"Agent","input":{"description":"Reader","prompt":"Read it"}}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"reader","tool_use_id":"read","task_type":"local_agent","description":"Reader","is_backgrounded":false}')
            [Console]::WriteLine('{"type":"assistant","uuid":"calls","parent_tool_use_id":"read","message":{"id":"calls","model":"fixture-model","content":[{"type":"tool_use","id":"list","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            Waits 'first'
            Asked 'after-its-call' 'PostToolUse' $own
            Said 'said-1' 'Done.'
            Waits 'second'
            Asked 'about-to-end' 'SubagentStop' $own
            Said 'said-2' 'Done again.'
            Asked 'ends' 'SubagentStop' $own
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"reader","tool_use_id":"read","status":"completed","summary":"Done again."}')
            Asked 'its-chat' 'PostToolUse' ''
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"read","content":"Done again."}]},"tool_use_result":{"agentId":"reader","content":[{"type":"text","text":"Done again."}]}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"answer","model":"fixture-model","content":[{"type":"text","text":"It read all."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"It read all.","usage":{"input_tokens":1,"output_tokens":1}}')
            continue
        }
        if ($mode -like 'Told while*') {
            # A sub-agent in the background makes a call while its agent only waits for it.
            Init
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"starts","content":[{"type":"tool_use","id":"read","name":"Agent","input":{"description":"Reader","prompt":"Read it all","run_in_background":true}}]}}')
            [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"reader","tool_use_id":"read","task_type":"local_agent","description":"Reader","is_backgrounded":true}')
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"read","content":"Launched"}]},"tool_use_result":{"isAsync":true,"status":"async_launched","agentId":"reader"}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":"read","message":{"id":"calls","content":[{"type":"tool_use","id":"list","name":"Bash","input":{"command":"ls"}}]}}')
            $answers = @(
                '{"type":"assistant","parent_tool_use_id":null,"message":{"id":"waits","content":[{"type":"text","text":"I wait for the reader."}]}}',
                '{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"I wait for the reader.","usage":{"input_tokens":10,"output_tokens":2}}'
            )
            if ($mode -like 'Told while it writes*') {
                # It has read that, and reports, before its agent is done with the answer.
                $steps = if ($mode -like '*, twice') { 'first', 'second' } else { 'first' }
                $told = @(foreach ($step in $steps) {
                    Waits $step
                    Asked $step 'PostToolUse' '"agent_id":"reader",'
                    $note = [Console]::ReadLine()
                    Logs $note
                    ($note | ConvertFrom-Json).uuid
                    Stands ($note | ConvertFrom-Json).uuid 'queued'
                })
                Ends
                $answers | ForEach-Object { [Console]::WriteLine($_) }
                Takes $told
                Reports
                continue
            }
            if ($mode -eq 'Told while it is stopped') {
                # Its agent is in a call as that is read. Stop fails the call, and the CLI does nothing from then on.
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"runs","content":[{"type":"tool_use","id":"own","name":"Bash","input":{"command":"ls"}}]}}')
                Waits 'first'
                Asked 'first' 'PostToolUse' '"agent_id":"reader",'
                # That comes with the end of the sub-agent.
                foreach ($line in 'interrupt', 'stop_task') { [void][Console]::ReadLine() }
                Asked 'its-end' 'PostToolUseFailure' ''
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"own","content":"Interrupted"}]}}')
                Start-Sleep -Seconds 60
                exit 0
            }
            $answers | ForEach-Object { [Console]::WriteLine($_) }
            Waits 'first'
            Asked 'after-its-call' 'PostToolUse' '"agent_id":"reader",'
            $reports = $mode -eq 'Told while it waits'
            continue
        }
        if ($mode -eq 'Parked gate') {
            # The reply ends; then, its process parked, a background task reports and the CLI starts
            # a turn of its own, whose command asks the gate while no reply listens.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"started","model":"fixture-model","content":[{"type":"text","text":"The tests run in the background."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"The tests run in the background.","usage":{"input_tokens":1,"output_tokens":1}}')
            $parked = Join-Path (Split-Path $PSCommandPath) 'parked'
            while (-not (Test-Path -LiteralPath $parked)) { Start-Sleep -Milliseconds 20 }
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"tests","status":"completed"}')
            Init
            foreach ($id in $gateHooks) {
                [Console]::WriteLine('{"type":"control_request","request_id":"parked-gate","request":{"subtype":"hook_callback","callback_id":"' + $id + '","input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo build"},"tool_use_id":"call-2"},"tool_use_id":"call-2"}}')
                Logs ([Console]::ReadLine())
            }
            # And what only a reply could give: one of Agent Studio's tools, a permission and a
            # form.
            foreach ($asked in @(
                '{"type":"control_request","request_id":"parked-tool","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"send_files","arguments":{}}}}}',
                '{"type":"control_request","request_id":"parked-permission","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":"call-3","input":{}}}',
                '{"type":"control_request","request_id":"parked-form","request":{"subtype":"elicitation","mcp_server_name":"linear","message":"Pick a team"}}'
            )) {
                [Console]::WriteLine($asked)
                Logs ([Console]::ReadLine())
            }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Built after the tests.","origin":{"kind":"task-notification"}}')
            continue
        }
        if ($mode -like 'Parked peer*') {
            # The reply ends; then, its process parked, another session's message reaches the CLI,
            # which begins a turn of its own for it, as Claude Code 2.1.337 does.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"first","model":"fixture-model","content":[{"type":"text","text":"Building."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Building.","usage":{"input_tokens":1,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            $parked = Join-Path (Split-Path $PSCommandPath) 'parked'
            while (-not (Test-Path -LiteralPath $parked)) { Start-Sleep -Milliseconds 20 }
            $peer = ''
            while (-not $peer) {
                try { $peer = [IO.File]::ReadAllText($parked).Trim() } catch { Start-Sleep -Milliseconds 20 }
            }
            [Console]::WriteLine('{"type":"command_lifecycle","command_uuid":"' + $peer + '","state":"started"}')
            Init
            [Console]::WriteLine('{"type":"system","subtype":"status","status":null}')
            [Console]::WriteLine('{"type":"user","uuid":"' + $peer + '","parent_tool_use_id":null,"isReplay":true,"isSynthetic":true,"origin":{"kind":"peer","from":"uds:x","name":"Builder","body":"The build is done."},"message":{"role":"user","content":"Another Claude session sent a message: The build is done."}}')
            if ($mode -eq 'Parked peer silent') {
                # Its answer is a message of its own back, with no words for the chat.
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"back","model":"fixture-model","content":[{"type":"tool_use","id":"send","name":"SendMessage","input":{"to":"uds:x","message":"Thanks"}}],"usage":{"input_tokens":1,"output_tokens":1}}}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"send","content":"Sent"}]}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"","usage":{"input_tokens":1,"output_tokens":1},"total_cost_usd":' + (Cost 0.002d) + '}')
            } else {
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"answer","model":"fixture-model","content":[{"type":"text","text":"Thanks, I will run the tests."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Thanks, I will run the tests.","usage":{"input_tokens":1,"output_tokens":1},"total_cost_usd":' + (Cost 0.002d) + '}')
            }
            [Console]::WriteLine('{"type":"command_lifecycle","command_uuid":"' + $peer + '","state":"completed"}')
            continue
        }
        if ($mode -eq 'Parked report') {
            # The reply ends; then, its process parked, a background command's end begins a turn of
            # the CLI's own, with no command and no message, as Claude Code 2.1.348 does.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"first","model":"fixture-model","content":[{"type":"text","text":"Building."}],"usage":{"input_tokens":1,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Building.","usage":{"input_tokens":1,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            $parked = Join-Path (Split-Path $PSCommandPath) 'parked'
            while (-not (Test-Path -LiteralPath $parked)) { Start-Sleep -Milliseconds 20 }
            # Windows may hold a file for a moment after it took its name.
            $first = ''
            while (-not $first) {
                try { $first = [IO.File]::ReadAllText($parked).Trim() } catch { Start-Sleep -Milliseconds 20 }
            }
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"ci","status":"completed","summary":"Background command \"CI\" completed (exit code 0)","parent_tool_use_id":null}')
            [Console]::WriteLine('{"type":"system","subtype":"session_state_changed","state":"running"}')
            Init
            [Console]::WriteLine('{"type":"system","subtype":"status","status":"requesting"}')
            [Console]::WriteLine('{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"report","model":"fixture-model","usage":{"input_tokens":3,"cache_read_input_tokens":900}}}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"uuid":"' + $first + '","message":{"id":"report","model":"fixture-model","content":[{"type":"text","text":"CI passed; the pull request is ready."}],"usage":{"input_tokens":3,"output_tokens":1}}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"CI passed; the pull request is ready.","origin":{"kind":"task-notification","producer":"session-task"},"usage":{"input_tokens":3,"output_tokens":1},"total_cost_usd":' + (Cost 0.002d) + '}')
            [Console]::WriteLine('{"type":"system","subtype":"session_state_changed","state":"idle"}')
            continue
        }
        if ($mode -like 'Tasks*') {
            # Claude Code keeps the tasks of a session: a call names only the one it changes.
            $calls = @(, @('TaskUpdate', '{"taskId":"1","status":"completed"}', '{"success":true,"taskId":"1"}'))
            if ($mode -eq 'Tasks made') {
                $calls = @(
                    @('TaskCreate', '{"subject":"Read"}', '{"task":{"id":"1","subject":"Read"}}'),
                    @('TaskCreate', '{"subject":"Write"}', '{"task":{"id":"2","subject":"Write"}}'),
                    @('TaskUpdate', '{"taskId":"1","status":"in_progress"}', '{"success":true,"taskId":"1"}')
                )
            }
            $n = 0
            foreach ($call in $calls) {
                $n += 1
                $id = "task-$turn-$n"
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"' + $id + '","content":[{"type":"tool_use","id":"' + $id + '","name":"' + $call[0] + '","input":' + $call[1] + '}]}}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"' + $id + '","content":"Done"}]},"tool_use_result":' + $call[2] + '}')
            }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"told-' + $turn + '","content":[{"type":"text","text":"Told."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Told.","usage":{"input_tokens":1,"output_tokens":1}}')
            continue
        }
        if ($mode -eq 'Writes to sessions') {
            # As Claude Code 2.1.358 answers: one by its pipe, and two by their names. The reply ends
            # once its test heard whose the sessions are.
            foreach ($sent in @(@('pipe', 'uds:bench-pipe', 'session'), @('name', 'bench-5e', 'name'), @('other', 'terminal-07', 'name'))) {
                $id = $sent[0]
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"' + $id + '","content":[{"type":"tool_use","id":"' + $id + '","name":"SendMessage","input":{"to":"' + $sent[1] + '","recipient_kind":"' + $sent[2] + '","type":"message","message":"By its ' + $id + '."}}]}}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"' + $id + '","content":"{}"}]},"tool_use_result":{"success":true,"message":"Sent","msg_id":"m-' + $id + '"}}')
            }
            $named = Join-Path (Split-Path $PSCommandPath) 'named'
            while (-not (Test-Path -LiteralPath $named)) { Start-Sleep -Milliseconds 20 }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"told","content":[{"type":"text","text":"Told them."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":4,"result":"Told them.","usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            continue
        }
        if ($mode -eq 'Run wait') {
            # The model waits for a workflow run's end.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"wait","content":[{"type":"tool_use","id":"wait-call","name":"mcp__agent_studio__workflow_status","input":{"id":"r","wait":true}}]}}')
            [Console]::WriteLine('{"type":"control_request","request_id":"wait-request","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"workflow_status","arguments":{"id":"r","wait":true}}}}}')
            Logs ([Console]::ReadLine())
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"wait-call","content":"Answered"}]}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"read","content":[{"type":"text","text":"Read it."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"Read it.","usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            continue
        }
        if ($mode -like 'Agents*') {
            # A background agent works on after the turn ends.
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"launch","content":[{"type":"tool_use","id":"agent-call","name":"Agent","input":{"description":"Researcher","prompt":"Research","run_in_background":true}}]}}')
            [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"agent-task","tool_use_id":"agent-call","task_type":"local_agent","description":"Researcher"}')
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"agent-call","content":"Launched"}]},"tool_use_result":{"isAsync":true,"status":"async_launched","agentId":"a1"}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"waiting","content":[{"type":"text","text":"I will write the plan once the agent reports back."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"I will write the plan once the agent reports back.","usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":"agent-call","message":{"id":"child","content":[{"type":"tool_use","id":"child-read","name":"Read","input":{"file_path":"notes.txt"}}]}}')
            if ($mode -eq 'Agents late') { $late = $true } else { $agent = $true }
            continue
        }
        if ($agent) {
            # A message while the agent works starts a turn at once; the agent reports after it.
            if ($mode -match '\n') { $mode = 'another chat' }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"answer","content":[{"type":"text","text":"Answering ' + $mode + '"}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Answering ' + $mode + '","usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            $agent = $false
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":"agent-call","message":{"content":[{"type":"tool_result","tool_use_id":"child-read","content":"PRIVATE_NOTES"}]}}')
            [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"agent-task","tool_use_id":"agent-call","status":"completed","summary":"Research done"}')
            Init
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"plan","content":[{"type":"text","text":"The plan is ready."}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"The plan is ready.","usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + ',"origin":{"kind":"task-notification"}}')
            continue
        }
        if ($mode -like 'Unread*') {
            # As in Claude Code 2.1.337, an agent in the background finishes while the model writes
            # the last message of its turn: its report waits in the CLI's queue for that turn's end.
            $named = $mode -ne 'Unread unnamed'
            $run = if ($named) { '"run_id":"run-reviewer",' } else { '' }
            $start = '"task_type":"local_agent","description":"Type design"'
            if ($named) { $start += ',"spawn_depth":1,"is_backgrounded":' + $(if ($mode -eq 'Unread foreground') { 'false' } else { 'true' }) }
            $ended = @(
                ('{"type":"system","subtype":"task_updated","task_id":"reviewer",' + $run + '"patch":{"status":"completed"}}'),
                ('{"type":"system","subtype":"task_notification","task_id":"reviewer",' + $run + '"tool_use_id":"reviewer-call","status":"completed","summary":"Two findings"}')
            )
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"launch","content":[{"type":"tool_use","id":"reviewer-call","name":"Agent","input":{"description":"Type design","prompt":"Review the types","run_in_background":true}}]}}')
            [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"reviewer",' + $run + '"tool_use_id":"reviewer-call",' + $start + '}')
            if ($mode -eq 'Unread foreground') { $ended | ForEach-Object { [Console]::WriteLine($_) } }
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"reviewer-call","content":"Launched"}]}}')
            if ($mode -eq 'Unread nested') {
                # The agent starts one of its own, whose report it reads itself.
                [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"helper","run_id":"run-helper","tool_use_id":"helper-call","task_type":"local_agent","is_backgrounded":true,"parent_task_id":"reviewer","spawn_depth":2}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":"reviewer-call","message":{"content":[{"type":"tool_result","tool_use_id":"helper-call","content":"Launched"}]}}')
                [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"helper","run_id":"run-helper","status":"completed"}')
            }
            if ($mode -in @('Unread replayed', 'Unread nested')) {
                # It finishes while a call runs, so the model reads its report in the same turn.
                $ended | ForEach-Object { [Console]::WriteLine($_) }
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"isReplay":true' + $reported + ',"message":{"role":"user","content":"<task-notification>\n<task-id>reviewer</task-id>\n<status>completed</status>\n</task-notification>"}}')
            }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"holding","model":"fixture-model","content":[{"type":"text","text":"Holding it until the agent reports back."}],"usage":{"input_tokens":10,"output_tokens":2}}}')
            if ($mode -notin @('Unread replayed', 'Unread nested', 'Unread foreground')) { $ended | ForEach-Object { [Console]::WriteLine($_) } }
            if ($mode -like 'Unread stop*') {
                # The turn goes on until the user stops it.
                $queued = $mode -ne 'Unread stop lost'
                $open = $true
                continue
            }
            if ($mode -eq 'Unread overloaded') {
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":true,"num_turns":2,"result":"API Error: 529 Overloaded","origin":{"kind":"human"},"usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            } else {
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"Holding it until the agent reports back.","origin":{"kind":"human"},"usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            }
            if ($mode -in @('Unread taken', 'Unread nested')) { [Console]::WriteLine($idle) }
            if ($mode -in @('Unread taken', 'Unread nested', 'Unread lost', 'Unread replayed', 'Unread foreground')) { continue }
            if ($mode -in @('Unread behind a hook', 'Unread refused')) {
                # The turn begins with the user's own hooks for its prompt, however long they take.
                [Console]::WriteLine('{"type":"system","subtype":"hook_started","hook_id":"hook-1","hook_name":"UserPromptSubmit","hook_event":"UserPromptSubmit"}')
                if ($mode -eq 'Unread behind a hook') { Start-Sleep -Milliseconds 3000 }
                [Console]::WriteLine('{"type":"system","subtype":"hook_response","hook_id":"hook-1","hook_name":"UserPromptSubmit","hook_event":"UserPromptSubmit","outcome":"success"}')
            }
            # The CLI begins the turn that gives the model the report.
            Init
            if ($mode -eq 'Unread refused') {
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"UserPromptSubmit operation blocked by hook:\nNo reports here."' + $reported + ',"total_cost_usd":' + (Cost 0d) + '}')
                [Console]::WriteLine($idle)
                continue
            }
            if ($mode -eq 'Unread wordless') {
                [Console]::WriteLine('{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"silent","model":"fixture-model"}}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":""' + $reported + ',"usage":{"input_tokens":20,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
                [Console]::WriteLine($idle)
                continue
            }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"posted","model":"fixture-model","content":[{"type":"text","text":"Posted the review."}],"usage":{"input_tokens":20,"output_tokens":3}}}')
            $ending = if ($named) { $reported } else { ',"origin":{"kind":"task-notification"}' }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Posted the review."' + $ending + ',"usage":{"input_tokens":20,"output_tokens":3},"total_cost_usd":' + (Cost 0.002d) + '}')
            if ($named) { [Console]::WriteLine($idle) }
            continue
        }
        if ($mode -in @('Batched', 'Behind monitor')) {
            # Two runs go to the background and are declared. As in Claude Code 2.1.332, each
            # task's lines name its run, and so does the result of the turn reporting it.
            foreach ($task in @('left', 'right')) {
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"' + $task + '","content":[{"type":"tool_use","id":"' + $task + '-call","name":"Bash","input":{"run_in_background":true}}]}}')
                [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"' + $task + '","run_id":"run-' + $task + '","tool_use_id":"' + $task + '-call","task_type":"local_bash"}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"' + $task + '-call","content":"Running in background"}]},"tool_use_result":{"backgroundTaskId":"' + $task + '"}}')
            }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"await","content":[{"type":"tool_use","id":"await-call","name":"mcp__agent_studio__await_background_tasks","input":{"task_ids":["left","right"]}}]}}')
            [Console]::WriteLine('{"type":"control_request","request_id":"await-request","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"await_background_tasks","arguments":{"task_ids":["left","right"]}}}}}')
            Logs ([Console]::ReadLine())
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"await-call","content":"Registered"}]}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"waiting","content":[{"type":"text","text":"Waiting on both runs"}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"Waiting on both runs","origin":{"kind":"human"},"usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            Start-Sleep -Milliseconds 300
            foreach ($task in @('left', 'right')) {
                [Console]::WriteLine('{"type":"system","subtype":"task_updated","task_id":"' + $task + '","run_id":"run-' + $task + '","patch":{"status":"completed"}}')
                [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"' + $task + '","run_id":"run-' + $task + '","status":"completed"}')
            }
            if ($mode -eq 'Behind monitor') {
                # A log watch's event, queued before the reports, takes the next turn first.
                Init
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"tick","content":[{"type":"text","text":"Still archiving"}]}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Still archiving","origin":{"kind":"task-notification","producer":"session-task"},"usage":{"input_tokens":5,"output_tokens":1},"total_cost_usd":' + (Cost 0.001d) + '}')
            }
            # The reports share one turn: the CLI ends the first one's command with an empty result.
            Init
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"","origin":{"kind":"task-notification","producer":"session-task","runId":"run-left"},"total_cost_usd":' + (Cost 0d) + '}')
            Init
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"report","content":[{"type":"text","text":"Both runs passed"}]}}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Both runs passed","origin":{"kind":"task-notification","producer":"session-task","runId":"run-right"},"usage":{"input_tokens":20,"output_tokens":3},"total_cost_usd":' + (Cost 0.002d) + '}')
            continue
        }
        if ($mode -like 'Await*') {
            # A dev server and a test run go to the background; only the tests are declared.
            foreach ($task in @('server', 'tests')) {
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"' + $task + '","content":[{"type":"tool_use","id":"' + $task + '-call","name":"Bash","input":{"run_in_background":true}}]}}')
                [Console]::WriteLine('{"type":"system","subtype":"task_started","task_id":"' + $task + '","tool_use_id":"' + $task + '-call","task_type":"local_bash"}')
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"' + $task + '-call","content":"Running in background"}]},"tool_use_result":{"backgroundTaskId":"' + $task + '"}}')
            }
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"await","content":[{"type":"tool_use","id":"await-call","name":"mcp__agent_studio__await_background_tasks","input":{"task_ids":["tests"]}}]}}')
            [Console]::WriteLine('{"type":"control_request","request_id":"await-request","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"await_background_tasks","arguments":{"task_ids":["tests"]}}}}}')
            Logs ([Console]::ReadLine())
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"await-call","content":"Registered"}]}}')
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"waiting","content":[{"type":"text","text":"Waiting for tests"}]}}')
            if ($mode -in @('Await race', 'Await replay', 'Await lost')) {
                # The tests finish after the model's last request of this turn.
                [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"tests","status":"completed"}')
            }
            if ($mode -eq 'Await replay') {
                [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"role":"user","content":"<task-notification>\n<task-id>tests</task-id>\n<status>completed</status>\n</task-notification>"}}')
            }
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":2,"result":"Waiting for tests","usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + '}')
            if ($mode -eq 'Await') {
                Start-Sleep -Milliseconds 500
                [Console]::WriteLine('{"type":"system","subtype":"task_updated","task_id":"tests","patch":{"status":"completed"}}')
                [Console]::WriteLine('{"type":"system","subtype":"task_notification","task_id":"tests","status":"completed"}')
            }
            if ($mode -in @('Await', 'Await race')) {
                # The CLI re-invokes the model with the finished task.
                Init
                [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"report","content":[{"type":"text","text":"Tests passed"}]}}')
                [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Tests passed","usage":{"input_tokens":20,"output_tokens":3},"total_cost_usd":' + (Cost 0.002d) + ',"origin":{"kind":"task-notification"}}')
            }
            continue
        }
        $prints = Join-Path (Split-Path $PSCommandPath) 'prints'
        if (Test-Path -LiteralPath $prints) {
            # A command writes into its task's file as it prints, which the CLI names and then removes.
            $file = (Get-Content -LiteralPath $prints -Raw).Trim()
            [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"run","content":[{"type":"tool_use","id":"cmd","name":"Bash","input":{"command":"npm test"}}]}}')
            [IO.File]::AppendAllText($file, "PRIVATE one`n")
            [Console]::WriteLine('{"type":"system","subtype":"task_started","session_id":"' + $env:STUDIO_TEST_SESSION + '","task_id":"b1","tool_use_id":"cmd","task_type":"local_bash","is_backgrounded":false}')
            Waits 'read-1'
            [IO.File]::AppendAllText($file, "PRIVATE two`n")
            Waits 'read-2'
            [IO.File]::AppendAllText($file, "PRIVATE three`n")
            Waits 'read-3'
            [Console]::WriteLine('{"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"cmd","content":"PRIVATE"}]},"tool_use_result":{"stdout":"PRIVATE one\nPRIVATE two\nPRIVATE three","stderr":"","interrupted":false}}')
            [IO.File]::Delete($file)
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Done"}')
            continue
        }
        if (Test-Path -LiteralPath (Join-Path (Split-Path $PSCommandPath) 'tool-progress')) {
            [Console]::WriteLine('{"type":"assistant","message":{"content":[{"type":"tool_use","id":"cmd","name":"Bash","input":{}}]}}')
            [Console]::WriteLine('{"type":"tool_progress","tool_use_id":"cmd","parent_tool_use_id":null,"tool_name":"Bash","elapsed_time_seconds":12.5,"message":"PRIVATE_OUTPUT"}')
            Start-Sleep -Milliseconds 2200
            [Console]::WriteLine('{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"cmd","content":"PRIVATE_OUTPUT"}]}}')
            [Console]::WriteLine('{"type":"tool_progress","tool_use_id":"cmd","parent_tool_use_id":null,"elapsed_time_seconds":90}')
            [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Done"}')
            continue
        }
        [Console]::WriteLine('{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg' + $turn + '"}}}')
        [Console]::WriteLine('{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}}')
        [Console]::WriteLine('{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Compare paths."}}}')
        [Console]::WriteLine('{"type":"assistant","parent_tool_use_id":null,"message":{"id":"msg' + $turn + '","model":"fixture-model","content":[{"type":"thinking","thinking":"Compare paths."},{"type":"text","text":"Turn ' + $turn + '"}],"usage":{"input_tokens":10,"output_tokens":2}}}')
        if ($turn -eq 1 -and $env:STUDIO_TEST_HANG -eq 'true') {
            # Keep the turn open like a long tool call while still reading control requests.
            $open = $true
            continue
        }
        [Console]::WriteLine('{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"Turn ' + $turn + '","usage":{"input_tokens":10,"output_tokens":2},"total_cost_usd":' + (Cost 0.001d) + $part + '}')
    }
}
"#;

#[tokio::test]
async fn claude_tool_progress_native_loop_ticks_without_output_or_late_revival() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("tool-progress"), "enabled").unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Progress"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let (result, events) = turn(
        &mut process,
        &request,
        CancellationToken::new(),
        false,
        false,
    )
    .await;
    process.kill().await;
    assert_eq!(result.unwrap().0, "complete");
    assert!(!serde_json::to_string(&events).unwrap().contains("PRIVATE"));
    let tools: Vec<_> = events
        .into_iter()
        .filter_map(|e| match e {
            RunEvent::Tool { tool } => Some(serde_json::to_value(tool).unwrap()),
            _ => None,
        })
        .collect();
    assert!(tools
        .iter()
        .any(|t| t["status"] == "running" && t["elapsedMs"].as_u64().unwrap_or(0) >= 13000));
    assert!(tools.last().unwrap()["elapsedMs"].as_u64().unwrap() < 90000);
    assert_eq!(tools.last().unwrap()["status"], "complete");
    assert_eq!(tools.last().unwrap()["progress"]["kind"], "heartbeat");
}

/// Whoever has a command open reads what it prints while it runs, from the file Claude Code keeps it
/// in, and its reply tells nothing of that.
#[tokio::test]
async fn a_command_is_read_while_it_runs_and_no_more_once_it_ended() {
    use crate::live_output::{Live, Reply};
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Prints"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    // Where Claude Code keeps such files, in a folder of the test's own there.
    let temporary = std::env::temp_dir().join("claude");
    std::fs::create_dir_all(&temporary).unwrap();
    let works_in = tempfile::Builder::new()
        .prefix("studio-test-")
        .tempdir_in(&temporary)
        .unwrap();
    let tasks = works_in.path().join(&session).join("tasks");
    std::fs::create_dir_all(&tasks).unwrap();
    let file = tasks.join("b1.output");
    std::fs::write(root.path().join("prints"), file.display().to_string()).unwrap();
    let mut process = fixture(root.path(), &session, false, false);
    let live = std::sync::Arc::new(Live::default());
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()))
        .with_printing(Reply::over(&live, &request.run_id));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    // Opened before it is known where it prints. Each line comes once the one before it was read.
    let reads = {
        let (live, run) = (live.clone(), request.run_id.clone());
        let folder = root.path().to_owned();
        tokio::spawn(async move {
            let mut parts = vec![live.read(&run, "claude:cmd", None).await];
            let mut came = 0;
            while !parts.last().unwrap().over {
                let place = parts.last().unwrap().place;
                let part = live.read(&run, "claude:cmd", Some(place)).await;
                if !part.lines.is_empty() {
                    came += 1;
                    std::fs::write(folder.join(format!("read-{came}")), "").unwrap();
                }
                parts.push(part);
            }
            parts
        })
    };
    let turn = stream_turn(
        &mut process,
        &request,
        Some(&channel),
        CancellationToken::new(),
        Some(&mut questions),
        false,
    );
    let result = tokio::time::timeout(Duration::from_secs(60), turn).await;
    assert_eq!(result.unwrap().unwrap().0, "complete");
    let parts = tokio::time::timeout(Duration::from_secs(10), reads)
        .await
        .expect("its end is told")
        .unwrap();
    process.kill().await;
    drop(channel);
    assert!(!parts[0].place.known, "nobody knows yet");
    let lines = parts.iter().map(|part| part.lines.as_str());
    let came: Vec<_> = lines.filter(|lines| !lines.is_empty()).collect();
    assert_eq!(came, ["PRIVATE one\n", "PRIVATE two\n", "PRIVATE three\n"]);
    let mut told = vec![];
    while let Ok(event) = received.try_recv() {
        told.push(event);
    }
    assert!(!serde_json::to_string(&told).unwrap().contains("PRIVATE"));
}

#[tokio::test]
async fn a_usage_limit_ends_the_reply_with_claude_codes_own_line() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Limit"}]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    process.fingerprint = crate::pool::fingerprint(&first, &process.exe).unwrap();
    let (result, events) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
    // Only that request was refused: the CLI waits for the next message, so the reply parks it.
    assert!(process.healthy && process.alive() && process.limited);
    assert!(waits_for_next_reply(&result, true));
    let line = "You've hit your session limit \u{b7} resets 1:50pm (America/Sao_Paulo)";
    assert_eq!(result.unwrap_err(), line);
    let limits: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::UsageLimit { usage_limit } => Some(usage_limit.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(limits.len(), 1);
    assert_eq!((limits[0].revision, limits[0].text.as_str()), (1, line));
    // The line is neither progress nor the answer, and the reply keeps the model that ran.
    assert!(!events.iter().any(|e| matches!(e,
        RunEvent::Progress { text, .. } | RunEvent::Text { text } if text.contains("hit your"))));
    assert!(events.iter().any(|e| matches!(e, RunEvent::Usage { usage }
        if usage.model.as_deref() == Some("fixture-model") && usage.context_input == Some(100))));
    // The chat goes on after the reset in the same CLI, which never resumes the session afresh.
    let pid = process.child.id();
    process.limited = false;
    process.turns += 1;
    process.park();
    drop(first);
    let next = request(
        root.path(),
        &conversation,
        serde_json::json!([
            {"role":"user","text":"Limit"},
            {"role":"assistant","text":""},
            {"role":"user","text":"Continue where you left off."}
        ]),
    );
    let fingerprint = crate::pool::fingerprint(&next, &process.exe).unwrap();
    assert!(process.serves(&fingerprint, next.native_session.as_ref().unwrap()));
    process.claim().await;
    let (result, _) = turn(&mut process, &next, CancellationToken::new(), true, false).await;
    assert_eq!(result.unwrap(), ("complete".into(), "Turn 2".into()));
    assert_eq!(process.child.id(), pid);
    assert!(process.healthy && !process.limited);
    process.kill().await;
}

#[test]
fn only_finished_stopped_or_limited_replies_keep_their_cli() {
    let ended = |status: &str| Ok((status.to_string(), String::new()));
    assert!(waits_for_next_reply(&ended("complete"), false));
    assert!(waits_for_next_reply(&ended("cancelled"), false));
    assert!(waits_for_next_reply(
        &Err("You've hit your weekly limit".into()),
        true
    ));
    assert!(!waits_for_next_reply(
        &Err("Claude could not resume".into()),
        false
    ));
}

#[tokio::test]
async fn a_refused_tool_hears_of_planning_only_while_the_cli_reports_plan_mode() {
    // A reply started in Build and one started in Plan differ until the CLI reports a mode.
    for (plan_mode, first) in [(false, "Dangerous rm operation"), (true, "While planning")] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let mut request = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"Refused"}]),
        );
        request.agent.plan_mode = plan_mode;
        let session = request.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        let (result, _) = turn(
            &mut process,
            &request,
            CancellationToken::new(),
            false,
            false,
        )
        .await;
        process.kill().await;
        assert_eq!(result.unwrap().0, "complete");
        let answers: Vec<_> = settings_input(root.path())
            .into_iter()
            .filter(|line| line["type"] == "control_response")
            .map(|line| {
                assert_eq!(line["response"]["response"]["behavior"], "deny");
                line["response"]["response"]["message"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(answers.len(), 3, "{answers:?}");
        assert!(answers[0].contains(first), "{answers:?}");
        assert!(answers[1].contains("While planning"), "{answers:?}");
        assert!(answers[2].contains("Dangerous rm operation"), "{answers:?}");
        assert!(!answers[2].contains("planning"), "{answers:?}");
    }
}

#[tokio::test]
async fn the_gate_refuses_commands_while_another_chat_measures_and_pc_wait_answers_once_it_ends() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Gated"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| Some("Chunk benchmark".into())),
        Box::new(Vec::new),
        None,
    );
    broker.reserve(
        "bench-run",
        "bench-chat",
        "Benchmark of chunk meshing",
        None,
    );
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker.clone(),
        &conversation,
        &request.run_id,
    ));
    // The chat measuring releases the computer once this chat waits for it.
    let release = {
        let broker = broker.clone();
        tokio::spawn(async move {
            while broker
                .snapshot()
                .reservations
                .first()
                .is_none_or(|r| r.held == 0)
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            broker.release("bench-chat")
        })
    };
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("the turn must finish");
    process.kill().await;
    assert_eq!(result.unwrap().0, "complete");
    assert!(release.await.unwrap().is_some());
    let input = settings_input(root.path());
    let init = input
        .iter()
        .find(|line| line["request"]["subtype"] == "initialize")
        .unwrap();
    assert_eq!(
        init["request"]["hooks"]["PreToolUse"][0]["matcher"],
        crate::reservations::tools::GATED
    );
    assert!(init["request"]["hooks"]["SessionStart"].is_array());
    no_hook_is_asked_for_that_can_lose_a_message(&init["request"]["hooks"]);
    let gate = input
        .iter()
        .find(|line| line["response"]["request_id"] == "gate-1")
        .unwrap();
    let refusal = &gate["response"]["response"]["hookSpecificOutput"];
    assert_eq!(refusal["permissionDecision"], "deny");
    assert!(refusal["permissionDecisionReason"]
        .as_str()
        .unwrap()
        .contains("the chat \"Chunk benchmark\""));
    let wait = input
        .iter()
        .find(|line| line["response"]["request_id"] == "wait-1")
        .unwrap();
    let text = wait["response"]["response"]["mcp_response"]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        text.starts_with("The computer is free again after"),
        "{text}"
    );
}

/// What the user writes to a sub-agent of a running reply reaches it with the answers to its hooks: after
/// its call, and instead of letting it end. Its record says where it read each, its chat hears of both
/// as the call that waited for it returns, and what one sends that has ended comes back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sub_agent_reads_what_its_user_writes_while_its_reply_runs() {
    use crate::background_work::{tells, Registry, Watch};
    use std::sync::atomic::{AtomicBool, Ordering};
    let root = tempfile::tempdir().unwrap();
    let app = crate::App::headless(&root.path().join("data"));
    app.manage(Registry::default());
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Told"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let watch = Watch::new(&conversation, Box::new(|_| {}));
    app.state::<Registry>().register(&watch);
    let mut process = watched(root.path(), &session, &watch);
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let recorded = Arc::new(AtomicBool::new(false));
    let records = recorded.clone();
    let channel = EventSink::new(move |event| {
        if let RunEvent::Tool { tool } = &event {
            let tool = serde_json::to_value(&**tool).unwrap();
            let is_told = tool["agents"][0].get("told").is_some();
            if is_told && !records.load(Ordering::SeqCst) {
                // Whoever were answered before this was told would be gone meanwhile.
                std::thread::sleep(Duration::from_millis(200));
                records.store(true, Ordering::SeqCst);
            }
            let _ = tx.send(tool);
        }
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker,
        &conversation,
        &request.run_id,
    ));
    let words = |text: &str| {
        let words = serde_json::json!({"id":uuid::Uuid::new_v4(),"text":text});
        serde_json::from_value::<tells::Words>(words).unwrap()
    };
    let folder = root.path().to_owned();
    let (writer, chat) = (app.clone(), conversation.clone());
    let first = tokio::spawn(async move {
        // The sub-agent is known once its reply decoded it.
        while tells::tell(&writer, &chat, "read", words("Skip the tests"))
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        recorded.load(Ordering::SeqCst)
    });
    let user = async {
        let was_told = first.await.unwrap();
        assert!(was_told, "its writer hears once its record is told");
        std::fs::write(folder.join("first"), "").unwrap();
        let path = folder.join("settings.jsonl");
        while !std::fs::read_to_string(&path).is_ok_and(|text| text.contains("after-its-call")) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tells::tell(&app, &conversation, "reader", words("And the docs"))
            .await
            .unwrap();
        std::fs::write(folder.join("second"), "").unwrap();
    };
    let turn = stream_turn(
        &mut process,
        &request,
        Some(&channel),
        CancellationToken::new(),
        Some(&mut questions),
        false,
    );
    let both = async { tokio::join!(turn, user) };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(30), both)
        .await
        .expect("the turn must finish");
    process.kill().await;
    assert_eq!(result.unwrap().0, "complete");
    let input = settings_input(root.path());
    let answer = |id: &str| {
        let own = input
            .iter()
            .find(|line| line["response"]["request_id"] == id);
        own.unwrap()["response"]["response"].clone()
    };
    let context = |id: &str| {
        let answer = answer(id);
        let text = answer["hookSpecificOutput"]["additionalContext"].as_str();
        text.unwrap_or_default().to_owned()
    };
    assert!(context("after-its-call").contains("Skip the tests"));
    let held = answer("about-to-end");
    assert_eq!(held["decision"], "block");
    assert!(held["reason"].as_str().unwrap().contains("And the docs"));
    assert_eq!(answer("ends"), serde_json::json!({}));
    let heard = context("its-chat");
    assert!(heard.contains("\"Reader\""), "{heard}");
    assert!(heard.contains("Skip the tests") && heard.contains("And the docs"));
    // It worked all the while, so nothing else told it.
    assert!(!input.iter().any(is_note));
    let mut told = serde_json::json!([]);
    while let Ok(tool) = events.try_recv() {
        if let Some(own) = tool["agents"][0].get("told") {
            told = own.clone();
        }
    }
    let places: Vec<_> = told
        .as_array()
        .unwrap()
        .iter()
        .map(|own| (own["after"].clone(), own["said"].clone()))
        .collect();
    let (first, second) = ((1.into(), 0.into()), (1.into(), 1.into()));
    assert_eq!(places, [first, second]);
    let late = tells::tell(&app, &conversation, "read", words("Too late")).await;
    assert!(late.is_err());
}

const READ_A_HALF: &str = "It read a half, as you asked it.";

/// Whether the CLI was handed `line` for its agent, as is, without an id, what goes ahead of a message.
fn is_note(line: &serde_json::Value) -> bool {
    line["shouldQuery"] == false && line["uuid"].is_string()
}

/// Whether `line` is ahead of a message, and tells its agent what was written to a sub-agent of its. It begins with
/// that, by which an import knows whose words those are.
fn tells_the_agent(line: &serde_json::Value) -> bool {
    let from = crate::background_work::tells::FROM_THE_APP;
    let text = line["message"]["content"][0]["text"].as_str();
    let tells = text.is_some_and(|text| text.starts_with(from));
    line["shouldQuery"] == false && line["uuid"].is_null() && tells
}

/// The chat's agent has heard, whoever reads its CLI by now.
async fn is_heard(watch: &crate::background_work::Watch) {
    let hears = async {
        while !watch.has_told_all() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let hears = tokio::time::timeout(Duration::from_secs(10), hears).await;
    hears.expect("the CLI took it");
}

/// The user of a reply with a sub-agent in the background, whose CLI does what a mode of the fixture says.
#[derive(Clone)]
struct Teller {
    folder: std::path::PathBuf,
    app: crate::App,
    conversation: String,
    run_id: String,
    hub: Questions,
    watch: Arc<crate::background_work::Watch>,
    cancel: CancellationToken,
}

impl Teller {
    /// Writes `text` to the sub-agent, which is known once its reply decoded it.
    async fn writes(&self, text: &str) {
        use crate::background_work::tells;
        let words = || {
            let words = serde_json::json!({"id":uuid::Uuid::new_v4(),"text":text});
            serde_json::from_value::<tells::Words>(words).unwrap()
        };
        while tells::tell(&self.app, &self.conversation, "reader", words())
            .await
            .is_err()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Has the CLI go on from where it waits for `step`.
    fn goes(&self, step: &str) {
        std::fs::write(self.folder.join(step), "").unwrap();
    }

    /// What the CLI was handed for its agent, in order.
    fn notes(&self) -> Vec<String> {
        let input = std::fs::read_to_string(self.folder.join("settings.jsonl"));
        let input = input.unwrap_or_default();
        let lines = input.lines();
        let lines = lines.filter_map(|line| serde_json::from_str(line).ok());
        let notes = lines.filter(is_note);
        let notes = notes.inspect(|note| assert!(note["origin"].is_null(), "nobody typed it"));
        let text = |note: serde_json::Value| note["message"]["content"][0]["text"].clone();
        notes
            .map(|note| text(note).as_str().unwrap().to_owned())
            .collect()
    }

    async fn has_notes(&self, count: usize) {
        while self.notes().len() < count {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Asks the sub-agent for half of it, which reads that, and the CLI is handed what its agent is to hear of it.
    async fn asks_a_half(&self) {
        self.writes("Read a half").await;
        self.goes("first");
        self.has_notes(1).await;
    }
}

/// What came of such a reply.
struct Told {
    teller: Teller,
    process: crate::pool::Process,
    result: (String, String),
    /// What it showed of itself, in order.
    shown: Vec<String>,
    _folder: tempfile::TempDir,
}

/// The reply to `mode`, and what its user `does` meanwhile.
async fn told<F: std::future::Future<Output = ()>>(
    mode: &str,
    does: impl FnOnce(Teller) -> F,
) -> Told {
    let root = tempfile::tempdir().unwrap();
    let app = crate::App::headless(&root.path().join("data"));
    app.manage(crate::background_work::Registry::default());
    let conversation = uuid::Uuid::new_v4().to_string();
    let messages = serde_json::json!([{"role":"user","text":mode}]);
    let request = request(root.path(), &conversation, messages);
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let watch = crate::background_work::watch(&app, &conversation, &session);
    let mut process = watched(root.path(), &session, &watch);
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let shown = Arc::new(Mutex::new(vec![]));
    let all = shown.clone();
    let channel = EventSink::new(move |event| {
        all.lock().unwrap().extend(match event {
            RunEvent::BackgroundWait { wait: Some(at) } => Some(format!("waits {at}")),
            RunEvent::BackgroundWait { wait: None } => Some("goes on".into()),
            RunEvent::Text { text } => Some(text),
            _ => None,
        });
        Ok(())
    });
    let hub = Questions::default();
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker,
        &conversation,
        &request.run_id,
    ));
    let teller = Teller {
        folder: root.path().into(),
        app,
        conversation,
        run_id: request.run_id.clone(),
        hub,
        watch,
        cancel: CancellationToken::new(),
    };
    let turn = stream_turn(
        &mut process,
        &request,
        Some(&channel),
        teller.cancel.clone(),
        Some(&mut questions),
        false,
    );
    let both = async { tokio::join!(turn, does(teller.clone())) };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(30), both)
        .await
        .expect("the turn must finish");
    let shown = std::mem::take(&mut *shown.lock().unwrap());
    Told {
        result: result.unwrap(),
        shown,
        process,
        teller,
        _folder: root,
    }
}

/// The agent of a chat hears what the user wrote to its sub-agent before that one's report, also where no call of its
/// brings it: a real one had called what its sub-agent said of the user a mistake (2026-12-29). Nothing of how it
/// hears shows.
#[tokio::test]
async fn an_agent_in_no_call_hears_what_was_written_to_its_sub_agent_ahead_of_the_report() {
    let (waits, before) = ("I wait for the reader.", vec!["waits 1", "goes on"]);
    for (mode, stretch) in [
        ("Told while it waits", before),
        // It ends before its agent's answer does, whose turn the next one follows at once.
        ("Told while it writes", vec![]),
    ] {
        let takes = |user: Teller| async move {
            user.asks_a_half().await;
            user.goes("takes");
        };
        let mut own = told(mode, takes).await;
        assert_eq!(
            own.result,
            ("complete".into(), READ_A_HALF.into()),
            "{mode}"
        );
        let from = crate::background_work::tells::FROM_THE_APP;
        let notes = own.teller.notes();
        assert_eq!(notes.len(), 1, "{mode}: it hears once");
        assert!(notes[0].starts_with(from), "{}", notes[0]);
        assert!(notes[0].contains("\"Reader\"") && notes[0].contains("Read a half"));
        assert!(own.teller.watch.has_told_all(), "{mode}");
        // What it says starts again as the report's turn begins, and not before.
        let mut all = vec![waits, "", READ_A_HALF];
        if let [begins, ends] = stretch[..] {
            all.insert(0, begins);
            all.insert(2, ends);
        }
        assert_eq!(own.shown, all, "{mode}");
        assert!(own.process.healthy && own.process.alive(), "{mode}");
        own.process.kill().await;
    }
}

/// What is written to it while its agent has yet to take that goes the same way, and nothing of either shows.
#[tokio::test]
async fn its_agent_is_told_of_more_before_it_took_the_first() {
    let twice = |user: Teller| async move {
        user.asks_a_half().await;
        user.writes("And its title").await;
        user.goes("second");
        user.has_notes(2).await;
        user.goes("takes");
    };
    let mut own = told("Told while it writes, twice", twice).await;
    assert_eq!(own.result, ("complete".into(), READ_A_HALF.into()));
    assert_eq!(own.shown, ["I wait for the reader.", "", READ_A_HALF]);
    let notes = own.teller.notes();
    for (note, words) in notes.iter().zip([[true, false], [false, true]]) {
        assert_eq!(
            ["Read a half", "And its title"].map(|own| note.contains(own)),
            words
        );
    }
    assert!(notes.len() == 2 && own.teller.watch.has_told_all());
    own.process.kill().await;
}

/// Stop ends the reply of a CLI that does nothing any more, also where its agent has yet to hear something. That goes
/// ahead of the chat's next message, whichever process has its session then.
#[tokio::test]
async fn a_cli_that_is_being_stopped_is_told_nothing_of_its_sub_agents() {
    let stops = |user: Teller| async move {
        // More than is taken off one's hands unread.
        user.writes(&"Read a half. ".repeat(300_000)).await;
        user.goes("first");
        while user.watch.has_told_all() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        user.cancel.cancel();
    };
    let own = told("Told while it is stopped", stops).await;
    assert_eq!(own.result.0, "cancelled");
    assert!(own.teller.notes().is_empty() && !own.process.healthy);
    let input = settings_input(&own.teller.folder);
    let mut answers = input.iter().map(|line| &line["response"]);
    let answer = answers.find(|own| own["request_id"] == "its-end");
    assert_eq!(answer.unwrap()["response"], serde_json::json!({}));
    let Teller {
        app,
        conversation,
        folder,
        ..
    } = &own.teller;
    let messages = serde_json::json!([{"role":"user","text":"Told while it is stopped"},
        {"role":"assistant","text":"Stopped"},{"role":"user","text":"/compact"}]);
    let mut next = request(folder, conversation, messages);
    next.compact = true;
    let session = next.native_session.as_ref().unwrap().id().to_string();
    let watch = crate::background_work::watch(app, conversation, &session);
    let mut process = watched(folder, &session, &watch);
    let never = CancellationToken::new();
    let (result, _) = turn(&mut process, &next, never, false, false).await;
    process.kill().await;
    let compacted = ("complete".into(), "Context compacted.".into());
    assert_eq!(result.unwrap(), compacted);
    assert!(watch.has_told_all());
    let input = settings_input(folder);
    let mut messages = input.iter().filter(|line| line["type"] == "user").rev();
    assert!(!tells_the_agent(messages.next().unwrap()));
    assert!(tells_the_agent(messages.next().unwrap()));
}

/// The CLI may take that once the reply is over, which it neither keeps nor is told of again.
#[tokio::test]
async fn what_its_agent_is_told_is_heard_whoever_reads_the_cli_by_then() {
    let asks = |user: Teller| async move { user.asks_a_half().await };
    let mut own = told("Told while it reports", asks).await;
    assert_eq!(own.result, ("complete".into(), READ_A_HALF.into()));
    assert!(own.process.healthy && own.process.alive());
    assert!(!own.teller.watch.has_told_all());
    own.process.park();
    own.teller.goes("takes");
    is_heard(&own.teller.watch).await;
    own.process.kill().await;
}

/// Nor does it end what goes on by then, as a compaction, which ends with a turn as empty.
#[tokio::test]
async fn a_compaction_waits_out_what_its_agent_is_still_being_told() {
    let asks = |user: Teller| async move { user.asks_a_half().await };
    let mut own = told("Told while it reports", asks).await;
    let messages = serde_json::json!([{"role":"user","text":"Told while it reports"},
        {"role":"assistant","text":READ_A_HALF},{"role":"user","text":"/compact"}]);
    let mut next = request(&own.teller.folder, &own.teller.conversation, messages);
    next.compact = true;
    let compacts = turn(
        &mut own.process,
        &next,
        CancellationToken::new(),
        true,
        false,
    );
    let late = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        own.teller.goes("takes");
    };
    let ((result, _), ()) = tokio::join!(compacts, late);
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "Context compacted.".into())
    );
    is_heard(&own.teller.watch).await;
    own.process.kill().await;
}

/// The next message takes over at once, with what its agent was told before it.
#[tokio::test]
async fn a_message_takes_over_from_a_reply_whose_agent_is_being_told() {
    let offers = Arc::new(Mutex::new(None));
    let offered = offers.clone();
    let takes_over = |user: Teller| async move {
        user.asks_a_half().await;
        let next = uuid::Uuid::new_v4().to_string();
        let sink = EventSink::new(|_| Ok(()));
        let next = user.hub.open(&next, None, sink).unwrap();
        let target = crate::providers::take_over::Target {
            run_id: user.run_id,
            wait: 1,
        };
        let offer = next.take_over.request(&target, "fixture".into()).unwrap();
        *offered.lock().unwrap() = Some((next, offer));
    };
    let mut own = told("Told while it goes on", takes_over).await;
    assert_eq!(own.result.1, "I wait for the reader.");
    assert!(own.process.hand_off.is_some() && own.process.carried.is_some());
    own.teller.goes("takes");
    is_heard(&own.teller.watch).await;
    own.process.kill().await;
}

/// A sub-agent the reply before left at work goes on, and may end, while the settings of the next one are being
/// applied: it reads what waits for it then as well, and its agent knows of that before it is asked anything more.
#[tokio::test]
async fn a_sub_agent_at_work_between_two_replies_reads_what_waits_for_it() {
    let own = between_two_replies("SubagentStop", [true, true], "Second").await;
    assert!(own.result == Ok("complete".into()) && own.watch.has_told_all() && own.received);
    assert_eq!(own.answer["decision"], "block");
    let reason = own.answer["reason"].as_str().unwrap();
    assert!(reason.contains("Skip the tests"));
    for just_then in [true, false] {
        let own = between_two_replies("PostToolUse", [false, just_then], "First").await;
        assert!(own.result == Ok("complete".into()) && own.watch.has_told_all());
        let adds = &own.answer["hookSpecificOutput"];
        assert_eq!(adds["hookEventName"], "PostToolUse");
        let adds = adds["additionalContext"].as_str().unwrap();
        assert!(adds.contains("Skip the tests"));
    }
}

/// What went ahead of a message is heard as that is answered, whatever comes of it, and not as something from before is.
#[tokio::test]
async fn an_agent_has_read_what_went_ahead_of_a_message_as_it_answers_that() {
    for (message, is_read) in [("Stale and gone", false), ("Begins and gone", true)] {
        let own = between_two_replies("PostToolUse", [true, true], message).await;
        assert!(own.result.is_err(), "{message}");
        assert_eq!(own.watch.has_told_all(), is_read, "{message}");
        assert!(!own.received, "{message}: the next reply says it again");
    }
}

/// What came of a sub-agent that reads what waits for it between two replies.
struct Between {
    /// How the next reply ended.
    result: Result<String, String>,
    watch: Arc<crate::background_work::Watch>,
    /// What its hook was answered with.
    answer: serde_json::Value,
    /// Whether the session is known to have the message.
    received: bool,
}

/// It asks the hook `event` then, as the settings of the reply to `message` stand `just_then`, or a while before. A chat
/// that `goes_on` brings nothing of its history.
async fn between_two_replies(
    event: &str,
    [goes_on, just_then]: [bool; 2],
    message: &str,
) -> Between {
    use crate::background_work::{tells, Event, Registry, Watch};
    use crate::protocol::{activity::ToolDecoder, workflow::WorkflowDecoder};
    let root = tempfile::tempdir().unwrap();
    let app = crate::App::headless(&root.path().join("data"));
    app.manage(Registry::default());
    let conversation = uuid::Uuid::new_v4().to_string();
    let asks = |messages| request(root.path(), &conversation, messages);
    let begins = if goes_on { "First" } else { message };
    let mut asked = asks(serde_json::json!([{"role":"user","text":begins}]));
    let session = asked.native_session.as_ref().unwrap().id().to_string();
    let told = Arc::new(std::sync::Mutex::new(vec![]));
    let sink = told.clone();
    let watch = Watch::new(
        &conversation,
        Box::new(move |event| {
            if let Event::Tool(own) = event {
                let record = serde_json::to_value(&own.tool).unwrap();
                sink.lock().unwrap().push((own.run_id, record));
            }
        }),
    );
    app.state::<Registry>().register(&watch);
    let mut process = watched(root.path(), &session, &watch);
    if goes_on {
        let never = CancellationToken::new();
        let (first, _) = turn(&mut process, &asked, never, false, false).await;
        assert_eq!(first.unwrap(), ("complete".into(), "Turn 1".into()));
        process.turns += 1;
        drop(asked);
        asked = asks(serde_json::json!([{"role":"user","text":"First"},
            {"role":"assistant","text":"Turn 1"},{"role":"user","text":message}]));
    }
    asked.agent.max_thinking_tokens = Some(1024);
    let was = std::fs::read_to_string(root.path().join("settings.jsonl")).unwrap_or_default();
    let mut earlier = ToolDecoder::default();
    for line in [
        serde_json::json!({"type":"system","subtype":"init","capabilities":["msg_lifecycle_v1"]}),
        serde_json::json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_use","id":"read","name":"Agent","input":{"description":"Reader","prompt":"Read it"}}]}}),
        serde_json::json!({"type":"system","subtype":"task_started","task_id":"reader","tool_use_id":"read",
            "task_type":"local_agent","description":"Reader","is_backgrounded":true}),
    ] {
        watch.observe(&line.to_string());
        earlier.decode("claude", &line);
    }
    watch.adopt("earlier", (earlier, WorkflowDecoder::default()), None, None);
    watch.follow(&asked.run_id);
    let words = serde_json::json!({"id":uuid::Uuid::new_v4(),"text":"Skip the tests"});
    let words = serde_json::from_value::<tells::Words>(words).unwrap();
    let (taken, ()) = tokio::join!(tells::tell(&app, &conversation, "reader", words), async {
        let ask = watch.told().await;
        watch.does(ask, &mut ToolDecoder::default()).answers();
    });
    taken.unwrap();
    std::fs::write(root.path().join("settings-hook"), event).unwrap();
    if just_then {
        std::fs::write(root.path().join("settings-just-then"), "").unwrap();
    }
    std::fs::write(root.path().join("takes"), "").unwrap();
    let never = CancellationToken::new();
    let (result, _) = turn(&mut process, &asked, never, goes_on, false).await;
    process.kill().await;
    let input = settings_input(root.path()).split_off(was.lines().count());
    let messages = input.iter().filter(|line| line["type"] == "user");
    let tells: Vec<_> = messages.map(tells_the_agent).collect();
    assert_eq!(tells, [true, false], "{event}");
    let mut answers = input.iter().map(|line| &line["response"]);
    let answer = answers.find(|own| own["request_id"] == "meanwhile");
    let answer = answer.unwrap()["response"].clone();
    let told = told.lock().unwrap();
    let (run, record) = told.last().unwrap();
    assert_eq!(run, "earlier");
    assert_eq!(record["agents"][0]["told"][0]["after"], 0);
    let bound = root.path().join("native-sessions");
    let bound = std::fs::read(bound.join(format!("{conversation}.json"))).unwrap();
    let bound: serde_json::Value = serde_json::from_slice(&bound).unwrap();
    Between {
        result: result.map(|(status, _)| status),
        watch,
        answer,
        received: bound["received"] == true,
    }
}

#[tokio::test]
async fn a_turn_a_parked_process_starts_by_itself_is_answered_as_a_reply_would() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Parked gate"}]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    process.fingerprint = crate::pool::fingerprint(&first, &process.exe).unwrap();
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let channel = EventSink::new(|_| Ok(()));
    let mut questions = Questions::default()
        .open(&first.run_id, None, channel.clone())
        .unwrap();
    questions.pc = Some(crate::reservations::tools::Session::new(
        broker,
        &conversation,
        &first.run_id,
    ));
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &first,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("the turn must finish");
    assert_eq!(result.unwrap().0, "complete");
    drop((questions, channel));
    // Parked, the CLI starts a turn of its own, whose command asks the gate. No reply runs, so
    // the process's output reader answers with no opinion and the command goes ahead, where
    // Claude Code would refuse it once the hook's timeout passed. What only a reply could give,
    // the turn hears refused, rather than waiting for good.
    process.turns += 1;
    process.park();
    std::fs::write(root.path().join("parked"), "").unwrap();
    let answered = |id: &str| {
        std::fs::read_to_string(root.path().join("settings.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .find(|line| line["response"]["request_id"] == id)
    };
    let form = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(answer) = answered("parked-form") {
                break answer;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("What the process asked while it was parked was never answered");
    let gate = answered("parked-gate").unwrap();
    assert_eq!(gate["type"], "control_response");
    assert_eq!(gate["response"]["subtype"], "success");
    assert_eq!(gate["response"]["response"], serde_json::json!({}));
    let tool = answered("parked-tool").unwrap();
    let result = &tool["response"]["response"]["mcp_response"];
    assert_eq!(result["id"], 9);
    assert_eq!(result["result"]["isError"], true);
    assert!(result["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("send_files did nothing"));
    let permission = answered("parked-permission").unwrap();
    assert_eq!(permission["response"]["response"]["behavior"], "deny");
    assert_eq!(
        form["response"]["response"],
        serde_json::json!({"action":"cancel"})
    );
    // The next reply takes the input back and goes on in the same CLI.
    let pid = process.child.id();
    drop(first);
    let next = request(
        root.path(),
        &conversation,
        serde_json::json!([
            {"role":"user","text":"Parked gate"},
            {"role":"assistant","text":"The tests run in the background."},
            {"role":"user","text":"After"}
        ]),
    );
    process.claim().await;
    let (result, _) = turn(&mut process, &next, CancellationToken::new(), true, false).await;
    assert_eq!(result.unwrap(), ("complete".into(), "Turn 2".into()));
    assert_eq!(process.child.id(), pid);
    assert!(process.healthy && process.alive());
    process.kill().await;
}

#[tokio::test]
async fn a_turn_a_parked_process_begins_for_another_session_s_message_becomes_a_reply() {
    for silent in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let mode = if silent {
            "Parked peer silent"
        } else {
            "Parked peer"
        };
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{ "role": "user", "text": mode }]),
        );
        let session = first.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        process.fingerprint = crate::pool::fingerprint(&first, &process.exe).unwrap();
        let (result, _) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
        assert_eq!(result.unwrap(), ("complete".into(), "Building.".into()));
        let sent = || {
            settings_input(root.path())
                .into_iter()
                .filter(|line| line["type"] == "user")
                .count()
        };
        let before = sent();
        // Parked, the process offers the turn the CLI begins by itself for the message.
        let (offers, mut offered) = tokio::sync::mpsc::unbounded_channel();
        process.adopt_turns(Some(Arc::new(move |serial, turn| {
            let crate::pool::OwnTurn::Peer(message) = turn else {
                panic!("a peer message's turn read as a report");
            };
            let id = message["uuid"].as_str().unwrap_or_default().to_owned();
            offers.send((serial, id)).unwrap();
            true
        })));
        process.turns += 1;
        process.park();
        let peer = uuid::Uuid::new_v4().to_string();
        std::fs::write(root.path().join("parked.tmp"), &peer).unwrap();
        std::fs::rename(root.path().join("parked.tmp"), root.path().join("parked")).unwrap();
        let (serial, id) = tokio::time::timeout(Duration::from_secs(20), offered.recv())
            .await
            .expect("the turn was never offered")
            .unwrap();
        assert_eq!((serial, id.as_str()), (process.serial, peer.as_str()));
        // The reply that takes it over runs with the parked reply's settings, without its
        // messages, under the message's id, and writes nothing to begin it.
        let mut adopted = crate::peer_replies::template(&first);
        assert!(adopted.messages.is_empty());
        adopted.run_id = peer.clone();
        process.adopted().await;
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
        let mut questions = Questions::default()
            .open(&adopted.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            take_turn(
                &mut process,
                &adopted,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                Turn::Adopted,
            ),
        )
        .await
        .expect("the turn must finish");
        drop((questions, channel));
        let mut all = vec![];
        while let Ok(event) = received.try_recv() {
            all.push(event);
        }
        let answer = if silent {
            ""
        } else {
            "Thanks, I will run the tests."
        };
        assert_eq!(
            result.unwrap(),
            ("complete".into(), answer.into()),
            "{mode}"
        );
        assert!(process.healthy && process.alive(), "{mode}");
        let recorded = serde_json::to_string(&all).unwrap();
        assert!(!recorded.contains("Another Claude session"), "{recorded}");
        if silent {
            assert!(
                recorded.contains(r#""operation":"sendMessage""#),
                "{recorded}"
            );
        }
        assert_eq!(sent(), before, "{mode}: nothing written to begin the turn");
        // The chat's next reply goes on in the same process and session, the message received.
        process.turns += 1;
        process.park();
        drop((first, adopted));
        let message = format!(
            "{}{}",
            crate::providers::sessions::PEER_MESSAGE,
            serde_json::json!({"from":"Builder","text":"The build is done."})
        );
        let next = request(
            root.path(),
            &conversation,
            serde_json::json!([
                { "role": "user", "text": mode },
                { "role": "assistant", "text": "Building." },
                { "role": "user", "text": message },
                { "role": "assistant", "text": answer },
                { "role": "user", "text": "After" }
            ]),
        );
        let fingerprint = crate::pool::fingerprint(&next, &process.exe).unwrap();
        assert!(process.serves(&fingerprint, next.native_session.as_ref().unwrap()));
        process.claim().await;
        let (result, _) = turn(&mut process, &next, CancellationToken::new(), true, false).await;
        assert_eq!(result.unwrap(), ("complete".into(), "Turn 2".into()));
        process.kill().await;
    }
}

#[tokio::test]
async fn a_turn_a_parked_process_begins_for_its_background_work_becomes_a_reply() {
    // Claude Code 2.1.348, probed 2026-12-16: a background command's end begins a turn with no
    // command and no message, so the reply is named by the turn's first message of the model's.
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mode = "Parked report";
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{ "role": "user", "text": mode }]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    process.fingerprint = crate::pool::fingerprint(&first, &process.exe).unwrap();
    let (result, _) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
    assert_eq!(result.unwrap(), ("complete".into(), "Building.".into()));
    let sent = || {
        settings_input(root.path())
            .into_iter()
            .filter(|line| line["type"] == "user")
            .count()
    };
    let before = sent();
    let (offers, mut offered) = tokio::sync::mpsc::unbounded_channel();
    process.adopt_turns(Some(Arc::new(move |serial, turn| {
        let crate::pool::OwnTurn::Report { first, .. } = turn else {
            panic!("a report's turn read as a message");
        };
        let id = first["uuid"].as_str().unwrap_or_default().to_owned();
        offers.send((serial, id)).unwrap();
        true
    })));
    process.turns += 1;
    process.park();
    let report = uuid::Uuid::new_v4().to_string();
    std::fs::write(root.path().join("parked.tmp"), &report).unwrap();
    std::fs::rename(root.path().join("parked.tmp"), root.path().join("parked")).unwrap();
    let (serial, id) = tokio::time::timeout(Duration::from_secs(20), offered.recv())
        .await
        .expect("the turn was never offered")
        .unwrap();
    assert_eq!((serial, id.as_str()), (process.serial, report.as_str()));
    // As the app takes it over: the parked reply's settings without its messages, which once
    // ended the app as the reply made a prompt it never sends (2026-12-17).
    let mut adopted = crate::peer_replies::template(&first);
    assert!(adopted.messages.is_empty());
    adopted.run_id = report.clone();
    process.adopted().await;
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |event| events.send(event).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&adopted.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        take_turn(
            &mut process,
            &adopted,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            Turn::Adopted,
        ),
    )
    .await
    .expect("the turn must finish");
    drop((questions, channel));
    let answer = "CI passed; the pull request is ready.";
    assert_eq!(result.unwrap(), ("complete".into(), answer.into()));
    assert!(process.healthy && process.alive());
    let mut all = vec![];
    while let Ok(event) = received.try_recv() {
        all.push(event);
    }
    assert!(serde_json::to_string(&all).unwrap().contains(answer));
    assert_eq!(sent(), before, "nothing written to begin the turn");
    // The chat's next reply goes on in the same process and session, the report received.
    process.turns += 1;
    process.park();
    drop((first, adopted));
    let message = format!(
        "{}{}",
        crate::providers::sessions::REPORT_MESSAGE,
        serde_json::json!({"text":"Background command \"CI\" completed (exit code 0)"})
    );
    let next = request(
        root.path(),
        &conversation,
        serde_json::json!([
            { "role": "user", "text": mode },
            { "role": "assistant", "text": "Building." },
            { "role": "user", "text": message },
            { "role": "assistant", "text": answer },
            { "role": "user", "text": "After" }
        ]),
    );
    let fingerprint = crate::pool::fingerprint(&next, &process.exe).unwrap();
    assert!(process.serves(&fingerprint, next.native_session.as_ref().unwrap()));
    process.claim().await;
    let (result, _) = turn(&mut process, &next, CancellationToken::new(), true, false).await;
    assert_eq!(result.unwrap(), ("complete".into(), "Turn 2".into()));
    process.kill().await;
}

/// The guidance a compaction's hooks gave, their pieces in order, from what the fixture read.
fn compaction_answer(root: &std::path::Path) -> Option<String> {
    let mut answers: Vec<(usize, Option<String>)> = settings_input(root)
        .into_iter()
        .filter_map(|line| {
            let id = line["response"]["request_id"].as_str()?;
            let n = id.strip_prefix("compact-hook-")?.parse().ok()?;
            assert_eq!(line["response"]["subtype"], "success");
            let output = &line["response"]["response"]["hookSpecificOutput"];
            let context = output["additionalContext"].as_str().map(|context| {
                assert_eq!(output["hookEventName"], "SessionStart");
                assert!(context.encode_utf16().count() <= 10_000);
                context.to_owned()
            });
            Some((n, context))
        })
        .collect();
    if answers.is_empty() {
        return None;
    }
    answers.sort_by_key(|(n, _)| *n);
    assert_eq!(answers.len(), 20, "Every registered hook is answered");
    // Pieces come first, and the hooks after the last piece have nothing to add.
    let given = answers
        .iter()
        .take_while(|(_, context)| context.is_some())
        .count();
    assert!(answers[given..]
        .iter()
        .all(|(_, context)| context.is_none()));
    Some(
        answers
            .into_iter()
            .filter_map(|(_, context)| context)
            .collect::<Vec<_>>()
            .join("\n\n"),
    )
}

#[tokio::test]
async fn a_compaction_hears_again_the_guidance_and_instructions_its_summary_replaced() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Compacting"}]),
    );
    request.agent.instructions = "Answer in French.".into();
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let (result, events) = turn(
        &mut process,
        &request,
        CancellationToken::new(),
        false,
        false,
    )
    .await;
    assert!(process.alive() && process.healthy);
    process.kill().await;
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "Compacted and done.".into())
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, RunEvent::Compaction{compaction} if compaction.status == "complete")));
    let init = settings_input(root.path())
        .into_iter()
        .find(|line| line["request"]["subtype"] == "initialize")
        .unwrap();
    // Beside the one that names the instruction files it loads as it goes.
    let mut hooks = crate::providers::after_compaction::hooks();
    hooks["InstructionsLoaded"] = crate::memories::hooks()["InstructionsLoaded"].clone();
    assert_eq!(init["request"]["hooks"], hooks);
    let context = compaction_answer(root.path()).expect("the hook was answered");
    for expected in [
        "Agent Studio",
        "mcp__agent_studio__send_files",
        "mcp__agent_studio__compare_files",
        "mcp__agent_studio__visualize",
        "Current user instructions for this conversation:\nAnswer in French.",
    ] {
        assert!(context.contains(expected), "{expected} in {context}");
    }
}

#[tokio::test]
async fn a_resumed_session_answers_after_its_notice_about_commands_left_running() {
    // The CLI of the first reply ends with a command still running, as when the app closes. The
    // next one reports the command stopped and ends that notice's turn, with or without a
    // request, before it takes the message.
    for mode in ["Stale", "Stale answered"] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"}]),
        );
        let session = first.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        let (result, _) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
        assert!(result.is_ok(), "{mode}");
        process.kill().await;
        drop(first);
        let next = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"},{"role":"assistant","text":"Turn 1"},{"role":"user","text":mode}]),
        );
        assert!(next.native_session.as_ref().unwrap().resumed, "{mode}");
        let mut process = fixture(root.path(), &session, false, false);
        let (result, events) =
            turn(&mut process, &next, CancellationToken::new(), false, false).await;
        assert_eq!(
            result.unwrap(),
            ("complete".into(), "Turn 1".into()),
            "{mode}"
        );
        assert!(process.alive() && process.healthy, "{mode}");
        assert!(
            !events.iter().any(|e| matches!(e,
                RunEvent::Activity { text } if text == "Waiting for background work to finish")),
            "{mode}"
        );
        process.kill().await;
    }
}

#[tokio::test]
async fn steering_requires_the_human_echo_and_kills_unconfirmed_input_at_completion() {
    for text in ["Correction", "Race completion"] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"}]),
        );
        let mut process = fixture(
            root.path(),
            first.native_session.as_ref().unwrap().id(),
            true,
            false,
        );
        let hub = Questions::default();
        let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
        let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
        let mut questions = hub.open(&first.run_id, None, channel.clone()).unwrap();
        let run_id = first.run_id.clone();
        let task = tokio::spawn(async move {
            let result = stream_turn(
                &mut process,
                &first,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            )
            .await;
            let healthy = process.healthy;
            process.kill().await;
            (result, healthy)
        });
        while let Some(e) = events.recv().await {
            if matches!(e, RunEvent::Progress { .. }) {
                break;
            }
        }
        let sent = hub
            .1
            .send(
                &run_id,
                None,
                crate::providers::steering::Input {
                    id: uuid::Uuid::new_v4().to_string(),
                    text: text.into(),
                },
            )
            .await;
        let (result, healthy) = task.await.unwrap();
        assert_eq!(sent.is_ok(), text == "Correction");
        assert_eq!(healthy, text == "Correction");
        assert_eq!(result.unwrap().0, "complete");
    }
}

#[tokio::test]
async fn declared_background_tests_hold_the_reply_until_the_model_reports_them() {
    for (mode, text) in [
        ("Await", "Tests passed"),
        ("Await race", "Tests passed"),
        ("Await replay", "Waiting for tests"),
        ("Await lost", "Waiting for tests"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":mode}]),
        );
        let session = first.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        let started = std::time::Instant::now();
        let (result, events) =
            turn(&mut process, &first, CancellationToken::new(), false, false).await;
        assert_eq!(result.unwrap(), ("complete".into(), text.into()), "{mode}");
        assert!(process.alive() && process.healthy, "{mode}");
        if mode == "Await lost" {
            // The CLI started no turn for the finished tests, so the reply ends after the grace.
            assert!(started.elapsed() >= FOLLOW_UP_GRACE);
        }
        let waiting = events.iter().any(|e| {
            matches!(e, RunEvent::Activity { text } if text == "Waiting for background work to finish")
        });
        // Tests that finished before the turn did leave nothing to wait for: the turn that
        // reports them begins at once.
        assert_eq!(waiting, mode == "Await", "{mode}");
        // The turn that reports the tests starts the answer again, so what it writes follows
        // the text the reply waited with instead of standing above it.
        let answers: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                RunEvent::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if text == "Tests passed" {
            assert_eq!(answers, ["Waiting for tests", "", text], "{mode}");
        } else {
            assert_eq!(answers, [text], "{mode}");
        }
        let accepted = settings_input(root.path())
            .into_iter()
            .find(|v| v["response"]["request_id"] == "await-request")
            .unwrap();
        let result = &accepted["response"]["response"]["mcp_response"]["result"];
        assert_eq!(result["isError"], false, "{mode}");
        if text == "Tests passed" {
            // The reply's token counts cover both of its CLI turns.
            assert!(events.iter().any(|e| matches!(e, RunEvent::Usage { usage } if usage.input == Some(30) && usage.output == Some(5))));
        }
        let cost = |events: &[RunEvent], expected: f64| {
            events.iter().any(|e| matches!(e, RunEvent::Usage { usage } if usage.cost_usd.is_some_and(|c| (c - expected).abs() < 1e-9)))
        };
        let charged = if text == "Tests passed" { 0.003 } else { 0.001 };
        assert!(cost(&events, charged), "{mode}");
        // A follow-up turn's init must not leave the delivered message unconfirmed, and
        // the next reply pays only for itself although the CLI reports a running total.
        drop(first);
        process.turns += 1;
        process.park();
        process.claim().await;
        let next = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":mode},{"role":"assistant","text":text},{"role":"user","text":"Next"}]),
        );
        let session = next.native_session.as_ref().unwrap();
        assert!(
            session.resumed && session.unconfirmed_message.is_none(),
            "{mode}"
        );
        assert!(!session.instructions_changed, "{mode}");
        let (result, events) =
            turn(&mut process, &next, CancellationToken::new(), true, false).await;
        assert!(result.is_ok(), "{mode}");
        assert!(cost(&events, 0.001), "{mode}");
        process.kill().await;
    }
}

#[tokio::test]
async fn a_reply_on_a_resumed_session_pays_only_for_its_own_work() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut messages = vec![];
    let mut process: Option<crate::pool::Process> = None;
    // A new session; a CLI that resumes it and goes on from the total the last one saved (what
    // the session cost elsewhere included); then that CLI's next reply.
    for (index, (saved, from)) in [(None, 0.0), (Some("7.5"), 7.5), (None, 7.501)]
        .into_iter()
        .enumerate()
    {
        messages.push(serde_json::json!({"role":"user","text":format!("Message {index}")}));
        let request = request(root.path(), &conversation, messages.clone().into());
        let session = request.native_session.as_ref().unwrap();
        assert_eq!(session.resumed, index > 0);
        if let Some(saved) = saved {
            std::fs::write(root.path().join("saved-cost"), saved).unwrap();
        }
        let reused = index == 2;
        if reused {
            let parked = process.as_mut().unwrap();
            parked.turns += 1;
            parked.park();
            parked.claim().await;
        } else {
            if let Some(mut previous) = process.take() {
                previous.kill().await;
            }
            process = Some(fixture(root.path(), session.id(), false, false));
        }
        let (result, events) = turn(
            process.as_mut().unwrap(),
            &request,
            CancellationToken::new(),
            reused,
            false,
        )
        .await;
        let (status, text) = result.unwrap();
        assert_eq!(status, "complete");
        messages.push(serde_json::json!({"role":"assistant","text":text}));
        let usage = events
            .iter()
            .rev()
            .find_map(|e| match e {
                RunEvent::Usage { usage } => Some(usage),
                _ => None,
            })
            .unwrap();
        let (cost, began) = (usage.cost_usd.unwrap(), usage.cost_from.unwrap());
        assert!((cost - 0.001).abs() < 1e-9, "Reply {index} cost {cost}");
        assert!((began - from).abs() < 1e-9, "Reply {index} from {began}");
    }
    process.unwrap().kill().await;
}

#[tokio::test]
async fn a_reply_waits_for_reports_behind_a_monitor_event_or_sharing_a_turn() {
    // Both ended the reply early on 2026-11-24 and 11-25: the turn a log watch's event took, and
    // the empty result before the turn two reports shared. Their work went on unseen.
    for (mode, expected, waits) in [
        (
            "Batched",
            vec!["Waiting on both runs", "", "Both runs passed"],
            1,
        ),
        (
            "Behind monitor",
            vec![
                "Waiting on both runs",
                "",
                "Still archiving",
                "",
                "Both runs passed",
            ],
            1,
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let request = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":mode}]),
        );
        let session = request.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        let (result, events) = turn(
            &mut process,
            &request,
            CancellationToken::new(),
            false,
            false,
        )
        .await;
        let parked = process.alive() && process.healthy;
        process.kill().await;
        assert_eq!(
            result.unwrap(),
            ("complete".into(), "Both runs passed".into()),
            "{mode}"
        );
        assert!(parked, "{mode}");
        let answers: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                RunEvent::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(answers, expected, "{mode}");
        // Neither the empty result before the shared turn nor the event's turn, which ends with
        // both reports there, announces a wait of its own.
        let waiting = events
            .iter()
            .filter(|e| {
                matches!(e, RunEvent::Activity { text } if text == "Waiting for background work to finish")
            })
            .count();
        assert_eq!(waiting, waits, "{mode}");
    }
}

/// A reply of the scripted CLI, with the time from its last answer to its end.
async fn reply_to(
    mode: &str,
) -> (
    Result<(String, String), String>,
    Vec<RunEvent>,
    Duration,
    bool,
) {
    let root = tempfile::tempdir().unwrap();
    let request = request(
        root.path(),
        &uuid::Uuid::new_v4().to_string(),
        serde_json::json!([{"role":"user","text":mode}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let events = Arc::new(Mutex::new(vec![]));
    let answered = Arc::new(Mutex::new(std::time::Instant::now()));
    let (all, last) = (events.clone(), answered.clone());
    let channel = EventSink::new(move |event| {
        if matches!(event, RunEvent::Text { .. }) {
            *last.lock().unwrap() = std::time::Instant::now();
        }
        all.lock().unwrap().push(event);
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("the reply must end");
    let settled = answered.lock().unwrap().elapsed();
    let parkable = process.alive() && process.healthy;
    process.kill().await;
    drop((questions, channel));
    let events = std::mem::take(&mut *events.lock().unwrap());
    (result, events, settled, parkable)
}

/// Whether the event tells that one of the reply's sub-agents finished.
fn agent_finished(event: &RunEvent) -> bool {
    let RunEvent::Tool { tool } = event else {
        return false;
    };
    let tool = serde_json::to_value(tool).unwrap();
    tool["agents"]
        .as_array()
        .is_some_and(|agents| agents.iter().any(|agent| agent["status"] == "complete"))
}

fn answers(events: &[RunEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            RunEvent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_reply_goes_on_with_the_report_of_an_agent_that_finished_during_its_last_message() {
    // A friend's workflow of 2026-12-08: the step ended completed with "Holding it until the
    // type-design agent reports back." while the CLI began the turn that would have posted the
    // review, which ended with the step.
    const HOLDING: &str = "Holding it until the agent reports back.";
    const POSTED: &str = "Posted the review.";
    for mode in [
        "Unread",
        // A CLI that names neither its tasks' runs nor when it is idle.
        "Unread unnamed",
        // The user's own hook for the turn's prompt takes longer than the grace for its start.
        "Unread behind a hook",
    ] {
        let (result, events, _, parkable) = reply_to(mode).await;
        assert_eq!(
            result.unwrap(),
            ("complete".into(), POSTED.into()),
            "{mode}"
        );
        assert!(parkable, "{mode}");
        // What the reply said while it held the result stands among its work.
        assert_eq!(answers(&events), [HOLDING, "", POSTED], "{mode}");
        // The report was there already, so no message could take the reply over meanwhile.
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, RunEvent::BackgroundWait { wait: Some(_) })),
            "{mode}"
        );
        assert!(
            events.iter().any(
                |e| matches!(e, RunEvent::Usage { usage } if usage.input == Some(30) && usage.output == Some(5))
            ),
            "{mode}"
        );
    }
    // The request the report interrupted may fail: the turn that reads it decides the reply.
    let (result, events, _, parkable) = reply_to("Unread overloaded").await;
    assert_eq!(result.unwrap(), ("complete".into(), POSTED.into()));
    assert!(parkable);
    assert_eq!(answers(&events), [POSTED]);
    // A hook that refuses the report leaves the reply its answer, and so does a model that has
    // nothing to add to it.
    for mode in ["Unread refused", "Unread wordless"] {
        let (result, events, settled, parkable) = reply_to(mode).await;
        assert_eq!(
            result.unwrap(),
            ("complete".into(), HOLDING.into()),
            "{mode}"
        );
        assert!(parkable, "{mode}");
        assert!(settled < FOLLOW_UP_GRACE / 2, "{mode} took {settled:?}");
        assert_eq!(answers(&events), [HOLDING, "", HOLDING], "{mode}");
    }
}

#[tokio::test]
async fn a_reply_whose_agents_reports_were_read_ends_at_once() {
    for mode in [
        // In the turn itself, between two calls.
        "Unread replayed",
        // As the call's own result.
        "Unread foreground",
        // In a way no line told of: the CLI says it is idle.
        "Unread taken",
        // By the agent that started it.
        "Unread nested",
    ] {
        let (result, events, settled, parkable) = reply_to(mode).await;
        assert_eq!(result.unwrap().0, "complete", "{mode}");
        assert!(parkable, "{mode}");
        assert!(settled < FOLLOW_UP_GRACE / 2, "{mode} took {settled:?}");
        assert_eq!(answers(&events).len(), 1, "{mode}");
    }
    // A CLI that says nothing more ends it after the grace.
    let (result, _, settled, parkable) = reply_to("Unread lost").await;
    assert_eq!(result.unwrap().0, "complete");
    assert!(parkable && settled >= FOLLOW_UP_GRACE, "{settled:?}");
}

#[tokio::test]
async fn stop_also_ends_the_turn_a_report_still_queued_begins() {
    // Until 2026-12-08 the reply ended at the interrupted turn, and the agent went on unseen in
    // the turn the CLI then began for the report.
    for (mode, interrupts) in [
        ("Unread stop", 2),
        // No turn comes for the report, of a CLI that does not say that it rests.
        ("Unread stop lost", 1),
        // That turn confirms no interrupt.
        ("Unread stop stuck", 2),
    ] {
        let root = tempfile::tempdir().unwrap();
        let request = request(
            root.path(),
            &uuid::Uuid::new_v4().to_string(),
            serde_json::json!([{"role":"user","text":mode}]),
        );
        let session = request.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &session, false, false);
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let ended = Arc::new(Mutex::new(std::time::Instant::now()));
        let last = ended.clone();
        let channel = EventSink::new(move |event| {
            // The agent finished while the model writes on.
            if agent_finished(&event) {
                *last.lock().unwrap() = std::time::Instant::now();
                stop.cancel();
            }
            Ok(())
        });
        let mut questions = Questions::default()
            .open(&request.run_id, None, channel.clone())
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                cancel,
                Some(&mut questions),
                false,
            ),
        )
        .await
        .expect("the reply must end");
        let took = ended.lock().unwrap().elapsed();
        assert_eq!(result.unwrap().0, "cancelled", "{mode}");
        // An unconfirmed Stop ends the process, and any other leaves it for the next reply.
        let stays = mode != "Unread stop stuck";
        assert_eq!(process.alive(), stays, "{mode}");
        assert_eq!(process.healthy, stays, "{mode}");
        let sent = settings_input(root.path())
            .into_iter()
            .filter(|v| v["request"]["subtype"] == "interrupt")
            .count();
        assert_eq!(sent, interrupts, "{mode}");
        if mode == "Unread stop" {
            assert!(took < crate::pool::INTERRUPT_GRACE / 2, "{took:?}");
        }
        if stays {
            process.kill().await;
        }
    }
}

#[tokio::test]
async fn stop_while_waiting_stops_only_declared_work_and_keeps_the_process() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Await stop"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let channel = EventSink::new(move |event| {
        // The CLI is idle between turns: an interrupt alone produces no result.
        if matches!(&event, RunEvent::Activity { text } if text == "Waiting for background work to finish")
        {
            stop.cancel();
        }
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            cancel,
            Some(&mut questions),
            false,
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        result.unwrap(),
        ("cancelled".into(), "Waiting for tests".into())
    );
    assert!(
        process.alive() && process.healthy,
        "acknowledged stops park the process without the kill fallback"
    );
    let stopped: Vec<_> = settings_input(root.path())
        .into_iter()
        .filter(|v| v["request"]["subtype"] == "stop_task")
        .map(|v| v["request"]["task_id"].clone())
        .collect();
    assert_eq!(stopped, ["tests"], "the dev server keeps running");
    process.kill().await;
}

#[tokio::test]
async fn one_task_is_ended_alone_while_its_reply_goes_on() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Await stop"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let watch = crate::background_work::Watch::new(&conversation, Box::new(|_| {}));
    let started = serde_json::json!({"type":"system","subtype":"task_started","task_id":"server","tool_use_id":"serve","task_type":"local_bash"});
    watch.observe(&started.to_string());
    process.background = Some(watch.clone());
    let ended = |root: &std::path::Path| -> Vec<serde_json::Value> {
        let sent = settings_input(root).into_iter();
        sent.filter(|v| v["request"]["subtype"] == "stop_task")
            .map(|v| v["request"]["task_id"].clone())
            .collect()
    };
    let (cancel, folder) = (CancellationToken::new(), root.path().to_owned());
    let stop = cancel.clone();
    let channel = EventSink::new(move |event| {
        if matches!(&event, RunEvent::Activity { text } if text == "Waiting for background work to finish")
        {
            let (watch, stop, folder) = (watch.clone(), stop.clone(), folder.clone());
            tokio::spawn(async move {
                // The reply's process is not parked, so that only the reply can write to it.
                let pool = crate::pool::Pool::default();
                let ends = watch.end("claude:serve", &pool);
                let _ = tokio::time::timeout(Duration::from_secs(1), ends).await;
                assert_eq!(ended(&folder), ["server"]);
                stop.cancel();
            });
        }
        Ok(())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &request,
            Some(&channel),
            cancel,
            Some(&mut questions),
            false,
        ),
    )
    .await
    .expect("the task was asked to end, and the reply went on until it was stopped");
    assert_eq!(result.unwrap().0, "cancelled");
    assert!(process.alive() && process.healthy);
    assert_eq!(ended(root.path()), ["server", "tests"]);
    process.kill().await;
}

#[tokio::test]
async fn a_steer_while_the_reply_waits_follows_the_answer_it_was_sent_after() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Agents"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let hub = Questions::default();
    let (tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut questions = hub.open(&request.run_id, None, channel.clone()).unwrap();
    let run_id = request.run_id.clone();
    let task = tokio::spawn(async move {
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            ),
        )
        .await;
        process.kill().await;
        result
    });
    // The turn ended with its answer while the agent works: the reply only waits.
    let mut seen = vec![];
    while let Some(event) = events.recv().await {
        let idle = matches!(event, RunEvent::BackgroundWait { wait: Some(1) });
        seen.push(event);
        if idle {
            break;
        }
    }
    let sent = hub
        .1
        .send(
            &run_id,
            None,
            crate::providers::steering::Input {
                id: uuid::Uuid::new_v4().to_string(),
                text: "Stop for now".into(),
            },
        )
        .await;
    assert_eq!(sent, Ok(()));
    let result = task.await.unwrap().expect("the reply must end");
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "The plan is ready.".into())
    );
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    // Each turn's answer is emptied as the next turn begins: ahead of the steer that began the
    // second, and of what the third wrote once the agent reported.
    let outline: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            RunEvent::Progress { text, .. } => Some(format!("comment: {text}")),
            RunEvent::Text { text } => Some(format!("answer: {text}")),
            RunEvent::Steering { steering, .. } => Some(format!("steer: {}", steering.text)),
            _ => None,
        })
        .collect();
    assert_eq!(
        outline,
        [
            "comment: I will write the plan once the agent reports back.",
            "answer: I will write the plan once the agent reports back.",
            "answer: ",
            "steer: Stop for now",
            "comment: Answering Stop for now",
            "answer: Answering Stop for now",
            "answer: ",
            "comment: The plan is ready.",
            "answer: The plan is ready.",
        ]
    );
}

/// A reply under way, which gives its process back as it ends.
type Reply = tokio::task::JoinHandle<(crate::pool::Process, Result<(String, String), String>)>;

/// A reply `request` asks for, which reads what other chats write to it through `broker`, where a
/// chat named `bench` replies too. Its events come through the channel.
fn read_by(
    broker: &Arc<crate::reservations::Broker>,
    request: RunRequest,
    mut process: crate::pool::Process,
    workflow: Option<crate::providers::workflow_calls::Context>,
) -> (Reply, tokio::sync::mpsc::UnboundedReceiver<RunEvent>) {
    let conversation = request.conversation_id.clone().unwrap();
    let (tx, events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    questions.workflow.attach(workflow);
    let pc =
        crate::reservations::tools::Session::new(broker.clone(), &conversation, &request.run_id);
    let shown = channel.clone();
    pc.show(Arc::new(move |message| shown.heard(message)));
    questions.pc = Some(pc);
    broker.run_started(&request.run_id, &conversation);
    broker.run_started("run-bench", "bench");
    let replies = async move {
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            stream_turn(
                &mut process,
                &request,
                Some(&channel),
                CancellationToken::new(),
                Some(&mut questions),
                false,
            ),
        )
        .await
        .expect("the reply must end");
        (process, result)
    };
    // It runs with the account that is asked for it.
    let task = tokio::spawn(crate::profiles::scope(crate::profiles::current(), replies));
    (task, events)
}

/// What an agent writes to another chat with Claude Code's own SendMessage is recorded as what it
/// writes with `chat_message` is, by the pipe of that chat's session as by the name its CLI lists it
/// under (requested 2026-12-27).
#[tokio::test]
async fn a_message_to_another_session_is_recorded_with_the_chat_it_went_to() {
    let root = tempfile::tempdir().unwrap();
    let account = root.path().join("account");
    std::fs::create_dir_all(account.join("sessions")).unwrap();
    for (file, session) in [
        (
            "1.json",
            r#"{"sessionId":"s-bench","name":"bench-5e","messagingSocketPath":"bench-pipe"}"#,
        ),
        // One of a terminal's.
        (
            "2.json",
            r#"{"sessionId":"s-07","name":"terminal-07","messagingSocketPath":"pipe-07"}"#,
        ),
    ] {
        std::fs::write(account.join("sessions").join(file), session).unwrap();
    }
    let profile = crate::profiles::Profile {
        provider: "claude".into(),
        root: Some(account),
        isolated: true,
        ..Default::default()
    };
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{ "role": "user", "text": "Writes to sessions" }]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let process = fixture(root.path(), &session, false, false);
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|chat| (chat == "bench").then(|| "Benchmarks".into())),
        Box::new(Vec::new),
        None,
    );
    let peer = |session: &str, socket: &str| crate::reservations::peers::Peer {
        session: session.into(),
        socket: Some(socket.into()),
    };
    broker.peer("bench", peer("s-bench", "bench-pipe"));
    let (reply, mut events) =
        crate::profiles::scope(profile, async { read_by(&broker, first, process, None) }).await;
    // Each is recorded as it was sent, and says which chat it went to once that is found, while the
    // reply goes on.
    let bench = "the chat \"Benchmarks\" (id bench)";
    let mut told = std::collections::BTreeMap::<String, Vec<String>>::new();
    let named = |told: &std::collections::BTreeMap<String, Vec<String>>, id: &str| {
        let all = told.get(&format!("claude:{id}"));
        all.is_some_and(|all| all.last().unwrap().starts_with(bench))
    };
    while !(named(&told, "pipe") && named(&told, "name") && told.contains_key("claude:other")) {
        let event = tokio::time::timeout(Duration::from_secs(15), events.recv()).await;
        let event = event.expect("the chats are named").expect("the reply runs");
        let RunEvent::Tool { tool } = event else {
            continue;
        };
        let tool = serde_json::to_value(tool).unwrap();
        if tool["status"] == "complete" {
            assert_eq!(tool["name"], "Message a chat");
            let said = tool["facts"][0]["value"].as_str().unwrap();
            let said = format!("{}: {said}", tool["detail"].as_str().unwrap());
            told.entry(tool["id"].as_str().unwrap().into())
                .or_default()
                .push(said);
        }
    }
    std::fs::write(root.path().join("named"), "").unwrap();
    let (mut process, result) = reply.await.unwrap();
    assert_eq!(result.unwrap().1, "Told them.");
    let told: Vec<_> = told.values().map(|all| all.as_slice()).collect();
    assert_eq!(
        told,
        [
            &[
                "the Claude session \"bench-5e\": By its name.".to_string(),
                format!("{bench}: By its name."),
            ][..],
            &["the Claude session \"terminal-07\": By its other.".to_string()],
            &[
                "another Claude session: By its pipe.".to_string(),
                format!("{bench}: By its pipe."),
            ],
        ]
    );
    process.kill().await;
}

/// An agent reads another chat's message with its next call, which one whose turn ended makes only
/// once its background work is done: a message lay in the sidebar for 8 minutes that way (found
/// 2026-12-08). It reads it at once instead, and waits on.
#[tokio::test]
async fn a_reply_that_only_waits_reads_another_chats_message_at_once() {
    for (mode, answer, waits) in [
        (
            "Agents",
            "The plan is ready.",
            vec![Some(1), None, Some(2), None],
        ),
        // The agent reports as the message goes out: the reply goes on until the CLI took it.
        ("Agents late", "Turn 2", vec![Some(1), None]),
    ] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{ "role": "user", "text": mode }]),
        );
        let session = first.native_session.as_ref().unwrap().id().to_string();
        let process = fixture(root.path(), &session, false, false);
        let broker = crate::reservations::Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(Vec::new),
            None,
        );
        let (reply, mut events) = read_by(&broker, first, process, None);
        let mut seen = vec![];
        while let Some(event) = events.recv().await {
            let idle = matches!(event, RunEvent::BackgroundWait { wait: Some(1) });
            seen.push(event);
            if idle {
                break;
            }
        }
        broker
            .message("bench", &conversation, "Main moved.", false)
            .unwrap();
        let (mut process, result) = reply.await.unwrap();
        assert_eq!(
            result.unwrap(),
            ("complete".into(), answer.into()),
            "{mode}"
        );
        assert!(broker.snapshot().messages.is_empty(), "{mode}");
        assert!(process.healthy && process.alive(), "{mode}");
        // The CLI took it as nobody's own words, with what to do after it.
        let sent = settings_input(root.path())
            .into_iter()
            .rfind(|line| line["type"] == "user")
            .unwrap();
        let text = sent["message"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("A message from another chat (id bench)")
                && text.contains("(not the user): Main moved.")
                && text.ends_with(crate::reservations::tools::WHILE_WAITING),
            "{mode}: {text}"
        );
        assert!(sent["origin"].is_null(), "{mode}");
        while let Ok(event) = events.try_recv() {
            seen.push(event);
        }
        // It shows in the reply's work, and the reply says when it only waits.
        assert!(
            serde_json::to_string(&seen)
                .unwrap()
                .contains(r#""operation":"receivedMessage""#),
            "{mode}"
        );
        let waited: Vec<_> = seen
            .iter()
            .filter_map(|e| match e {
                RunEvent::BackgroundWait { wait } => Some(*wait),
                _ => None,
            })
            .collect();
        assert_eq!(waited, waits, "{mode}");
        process.kill().await;
    }
}

/// A wait for a workflow run's end is a call that can take days, which a message ends as the user's
/// own does.
#[tokio::test]
async fn another_chats_message_ends_a_wait_for_a_workflow_run() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Run wait"}]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let process = fixture(root.path(), &session, false, false);
    let broker = crate::reservations::Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    let (tx, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let workflow = crate::providers::workflow_calls::Context {
        conversation_id: conversation.clone(),
        connection_id: None,
        mission: None,
        emit: Arc::new(move |call| tx.send(call.tool.clone()).unwrap()),
        is_job: None,
    };
    let (reply, _events) = read_by(&broker, first, process, Some(workflow));
    assert_eq!(asked.recv().await.as_deref(), Some("workflow_status"));
    broker
        .message("bench", &conversation, "Main moved.", false)
        .unwrap();
    let (mut process, result) = reply.await.unwrap();
    assert_eq!(result.unwrap(), ("complete".into(), "Read it.".into()));
    assert!(broker.snapshot().messages.is_empty());
    let answer = settings_input(root.path())
        .into_iter()
        .find(|line| line["response"]["request_id"] == "wait-request")
        .unwrap();
    let text = answer["response"]["response"]["mcp_response"]["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(
        text.starts_with(&crate::providers::workflow_calls::wait_interrupted(
            "workflow_status",
            crate::providers::workflow_calls::Writer::Chat
        )) && text.contains("(not the user): Main moved."),
        "{text}"
    );
    process.kill().await;
}

#[tokio::test]
async fn a_message_takes_over_a_reply_that_only_waits_for_a_background_agent() {
    use crate::background_work::{Event, Watch};
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Agents"}]),
    );
    let first_id = first.run_id.clone();
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let earlier = Arc::new(Mutex::new(vec![]));
    let sink = earlier.clone();
    process.background = Some(Watch::new(
        &conversation,
        Box::new(move |event| sink.lock().unwrap().push(event)),
    ));
    let hub = Questions::default();
    let (tx, mut first_events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut questions = hub.open(&first.run_id, None, channel.clone()).unwrap();
    let task = tokio::spawn(async move {
        let result = stream_turn(
            &mut process,
            &first,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut questions),
            false,
        )
        .await;
        (process, result, first)
    });
    // The turn ended while the agent works: the CLI is idle in the first stretch.
    let mut seen = vec![];
    while let Some(event) = first_events.recv().await {
        let idle = matches!(event, RunEvent::BackgroundWait { wait: Some(1) });
        seen.push(event);
        if idle {
            break;
        }
    }
    let next_id = uuid::Uuid::new_v4().to_string();
    let (tx, mut next_events) = tokio::sync::mpsc::unbounded_channel();
    let channel = EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string()));
    let mut next_questions = hub.open(&next_id, None, channel.clone()).unwrap();
    let target = |wait| crate::providers::take_over::Target {
        run_id: first_id.clone(),
        wait,
    };
    // Another stretch, or a launch identity that needs a new process, keeps the reply going.
    for (wait, identity, reason) in [
        (2, "fixture", take_over::BUSY),
        (1, "other", take_over::CHANGED),
    ] {
        let offer = next_questions
            .take_over
            .request(&target(wait), identity.into())
            .unwrap();
        assert_eq!(offer.await.unwrap().err().as_deref(), Some(reason));
    }
    let offer = next_questions
        .take_over
        .request(&target(1), "fixture".into())
        .unwrap();
    let (mut process, result, first) = task.await.unwrap();
    assert_eq!(
        result.unwrap(),
        (
            "complete".into(),
            "I will write the plan once the agent reports back.".into()
        )
    );
    // What execute does next: release the session and hand over the process.
    process.turns += 1;
    drop(first);
    assert!(process.carried.is_some());
    assert!(process.hand_off.take().unwrap().send(Ok(process)).is_ok());
    let mut process = offer.await.unwrap().ok().unwrap();
    let mut next = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Agents"},{"role":"assistant","text":"I will write the plan once the agent reports back."},{"role":"user","text":"Next"}]),
    );
    next.run_id = next_id;
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            &mut process,
            &next,
            Some(&channel),
            CancellationToken::new(),
            Some(&mut next_questions),
            true,
        ),
    )
    .await
    .unwrap();
    // The reply that took over answered at once, then waited for the agent's report.
    assert_eq!(
        result.unwrap(),
        ("complete".into(), "The plan is ready.".into())
    );
    assert!(process.alive() && process.healthy && process.carried.is_none());
    drop(channel);
    let mut events = vec![];
    while let Ok(event) = next_events.try_recv() {
        events.push(event);
    }
    assert!(events
        .iter()
        .any(|e| matches!(e, RunEvent::Progress { text, .. } if text == "Answering Next")));
    let waits: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::BackgroundWait { wait } => Some(*wait),
            _ => None,
        })
        .collect();
    assert_eq!(waits, [Some(1), None]);
    // The agent's later call and outcome belong to the reply that started it.
    assert!(!events.iter().any(|e| matches!(e, RunEvent::Tool { .. })));
    let earlier: Vec<_> = earlier
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            Event::Tool(outcome) if outcome.run_id == first_id => {
                Some(serde_json::to_value(&outcome.tool).unwrap())
            }
            _ => None,
        })
        .collect();
    assert!(earlier
        .iter()
        .any(|tool| tool["id"] == "claude:child-read" && tool["status"] == "complete"));
    let group = earlier
        .iter()
        .rfind(|tool| tool["id"] == "claude:agents")
        .unwrap();
    assert_eq!(group["agents"][0]["status"], "complete");
    assert_eq!(group["agents"][0]["result"], "Research done");
    assert!(!serde_json::to_string(&earlier).unwrap().contains("PRIVATE"));
    process.kill().await;
}

/// The real CLI is launched with the binding's --session-id, so the fixture echoes it.
fn fixture(
    root: &std::path::Path,
    session: &str,
    hang: bool,
    silent_interrupt: bool,
) -> crate::pool::Process {
    seen(root, session, hang, silent_interrupt, None)
}

/// The same, each of whose lines `watch` sees before anybody reads it, as in the app.
fn watched(
    root: &std::path::Path,
    session: &str,
    watch: &Arc<crate::background_work::Watch>,
) -> crate::pool::Process {
    let sees = crate::background_work::observer(None, Some(watch.clone()));
    let mut own = seen(root, session, false, false, sees);
    own.background = Some(watch.clone());
    own
}

fn seen(
    root: &std::path::Path,
    session: &str,
    hang: bool,
    silent_interrupt: bool,
    sees: Option<crate::pool::OutputObserver>,
) -> crate::pool::Process {
    let script = root.join("claude.ps1");
    std::fs::write(&script, FIXTURE).unwrap();
    let exe = crate::providers::Executable {
        provider: "claude".into(),
        program: "powershell.exe".into(),
        prefix: vec![],
        wsl: None,
    };
    let mut command = exe.command();
    command
        .args(["-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .env("STUDIO_TEST_SESSION", session)
        .env("STUDIO_TEST_HANG", hang.to_string())
        .env("STUDIO_TEST_SILENT_INTERRUPT", silent_interrupt.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn().unwrap();
    crate::pool::Process::new_observed(exe, child, "fixture".into(), session.into(), sees).unwrap()
}

fn request(root: &std::path::Path, conversation: &str, messages: serde_json::Value) -> RunRequest {
    let mut request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"claude","model":"fixture","instructions":""},"messages":messages})).unwrap();
    request.native_session = crate::providers::sessions::Session::prepare(root, &request).unwrap();
    assert!(request.native_session.is_some());
    request
}

/// Claude Code throws away the message a turn begins with, another chat's or the report of background work,
/// where the hook of that turn's beginning is not answered within its time ("UserPromptSubmit operation blocked
/// by hook"). One that begins milliseconds after the last asks for it as its process goes back to the chat, when
/// nobody hears: one in four of two messages sent at once was lost so (2.1.358, 2026-12-29).
fn no_hook_is_asked_for_that_can_lose_a_message(hooks: &serde_json::Value) {
    assert!(hooks["PostToolUse"].is_array());
    assert!(hooks.get("UserPromptSubmit").is_none(), "{hooks}");
}

/// What the CLI was handed.
fn settings_input(root: &std::path::Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(root.join("settings.jsonl")).unwrap();
    let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    lines.collect()
}

#[tokio::test]
async fn claude_settings_acknowledged_before_prompt_and_reused_without_restart() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let mut messages = serde_json::json!([{"role":"user","text":"First"}]);
    let mut process = None;
    let mut first_pid = None;
    for (index, (model, budget)) in [
        ("fixture", Some(1024)),
        ("other", Some(4096)),
        ("other", Some(4096)),
        ("", Some(0)),
        ("", None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = request(root.path(), &conversation, messages.clone());
        r.agent.model = model.into();
        r.agent.max_thinking_tokens = budget;
        r.claude_default_model = Some("configured-default".into());
        if process.is_none() {
            let mut p = fixture(
                root.path(),
                r.native_session.as_ref().unwrap().id(),
                false,
                false,
            );
            p.fingerprint = crate::pool::fingerprint(&r, &p.exe).unwrap();
            first_pid = p.child.id();
            process = Some(p);
        }
        let p = process.as_mut().unwrap();
        if index > 0 {
            assert!(p.serves(
                &crate::pool::fingerprint(&r, &p.exe).unwrap(),
                r.native_session.as_ref().unwrap()
            ));
            p.claim().await;
        }
        let (result, _) = turn(p, &r, CancellationToken::new(), index > 0, false).await;
        assert_eq!(
            result.unwrap(),
            ("complete".into(), format!("Turn {}", index + 1))
        );
        assert_eq!(p.child.id(), first_pid);
        assert!(p.healthy && p.alive());
        p.turns += 1;
        p.park();
        messages.as_array_mut().unwrap().extend([
            serde_json::json!({"role":"assistant","text":format!("Turn {}", index + 1)}),
            serde_json::json!({"role":"user","text":"Next"}),
        ]);
    }
    process.as_mut().unwrap().kill().await;
    // Each reply also asks where the CLI compacts as its request begins (`compact_window`),
    // which the fixture reads whenever it gets to it.
    let input: Vec<_> = settings_input(root.path())
        .into_iter()
        .filter(|v| v["request"]["subtype"] != "get_context_usage")
        .collect();
    let controls: Vec<_> = input
        .iter()
        .filter(|v| v["type"] == "control_request" && v["request"]["subtype"] != "initialize")
        .map(|v| v["request"].clone())
        .collect();
    assert_eq!(
        controls,
        vec![
            serde_json::json!({"subtype":"set_max_thinking_tokens","max_thinking_tokens":1024}),
            serde_json::json!({"subtype":"set_model","model":"other"}),
            serde_json::json!({"subtype":"set_max_thinking_tokens","max_thinking_tokens":4096}),
            serde_json::json!({"subtype":"set_model","model":"configured-default"}),
            serde_json::json!({"subtype":"set_max_thinking_tokens","max_thinking_tokens":0}),
            serde_json::json!({"subtype":"set_max_thinking_tokens","max_thinking_tokens":null}),
        ]
    );
    let order: Vec<_> = input
        .iter()
        .filter(|v| v["shouldQuery"] != false)
        .map(|v| {
            if v["type"] == "user" {
                "user"
            } else {
                v["request"]["subtype"].as_str().unwrap()
            }
        })
        .collect();
    assert_eq!(
        order,
        [
            "initialize",
            "set_max_thinking_tokens",
            "user",
            "set_model",
            "set_max_thinking_tokens",
            "user",
            "user",
            "set_model",
            "set_max_thinking_tokens",
            "user",
            "set_max_thinking_tokens",
            "user"
        ]
    );
}

#[tokio::test]
async fn a_reply_reads_where_claude_code_compacts_while_its_request_runs() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let request = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Window"}]),
    );
    let session = request.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let (result, events) = turn(
        &mut process,
        &request,
        CancellationToken::new(),
        false,
        false,
    )
    .await;
    process.kill().await;
    assert_eq!(result.unwrap(), ("complete".into(), "Measured".into()));
    let question = settings_input(root.path())
        .into_iter()
        .find(|v| v["request"]["subtype"] == "get_context_usage")
        .expect("the request's start asks the CLI");
    assert_eq!(question["request"]["detail"], "summary");
    let readings: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::Usage { usage } => Some(usage),
            _ => None,
        })
        .collect();
    // The request's reading comes first, then again with the window the CLI compacts in, and
    // the result keeps it beside the model's own window.
    assert_eq!(
        readings
            .iter()
            .map(|u| (u.context_input, u.compact_window, u.compact_at))
            .collect::<Vec<_>>(),
        [
            (Some(90030), None, None),
            (Some(90030), Some(400000), Some(367000)),
            (Some(90030), Some(400000), Some(367000)),
        ]
    );
    let last = readings.last().unwrap();
    assert_eq!(last.context_window, Some(1000000));
    let saved = serde_json::to_value(last).unwrap();
    assert_eq!(
        (&saved["compactWindow"], &saved["compactAt"]),
        (&serde_json::json!(400000), &serde_json::json!(367000))
    );
}

#[tokio::test]
async fn claude_settings_failure_never_sends_the_prompt_or_reuses_partial_state() {
    for mode in ["reject", "partial", "exit", "cancel", "wait"] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let r = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"}]),
        );
        let mut process = fixture(
            root.path(),
            r.native_session.as_ref().unwrap().id(),
            false,
            false,
        );
        assert!(
            turn(&mut process, &r, CancellationToken::new(), false, false)
                .await
                .0
                .is_ok()
        );
        drop(r);
        let before = process.claude_settings.clone();
        let mut r = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"},{"role":"assistant","text":"Turn 1"},{"role":"user","text":"Must not send"}]),
        );
        r.agent.model = "other".into();
        r.agent.max_thinking_tokens = Some(4096);
        std::fs::write(
            root.path().join("settings-mode"),
            if matches!(mode, "cancel" | "wait") {
                "hang"
            } else {
                mode
            },
        )
        .unwrap();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let task = tokio::spawn(async move {
            let result = stream_turn(&mut process, &r, None, cancel, None, true).await;
            (process, result)
        });
        if matches!(mode, "cancel" | "wait") {
            tokio::time::timeout(Duration::from_secs(10), async {
                while !settings_input(root.path())
                    .iter()
                    .any(|v| v["request"]["subtype"] == "set_model")
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            if mode == "wait" {
                // No acknowledgement deadline: the reply waits for the CLI however long it
                // takes, until the user stops it.
                tokio::time::pause();
                tokio::time::advance(Duration::from_secs(60 * 60)).await;
                tokio::time::resume();
                tokio::time::sleep(Duration::from_millis(200)).await;
                assert!(!task.is_finished(), "settings have no deadline");
            }
            stop.cancel();
        }
        let (mut process, result) = task.await.unwrap();
        if matches!(mode, "cancel" | "wait") {
            assert_eq!(result.unwrap().0, "cancelled");
        } else {
            let error = result.unwrap_err();
            assert!(!error.contains("PRIVATE"));
        }
        assert!(!process.healthy);
        assert_eq!(process.claude_settings, before);
        process.kill().await;
        assert_eq!(
            settings_input(root.path())
                .iter()
                .filter(|v| v["type"] == "user" && v["shouldQuery"] != false)
                .count(),
            1,
            "{mode}: no second human message"
        );
    }
}

#[tokio::test]
async fn manual_compaction_requires_a_boundary_and_keeps_the_native_process() {
    for command in ["/compact", "/compact missing"] {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let first = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"}]),
        );
        let id = first.native_session.as_ref().unwrap().id().to_string();
        let mut process = fixture(root.path(), &id, false, false);
        assert!(
            turn(&mut process, &first, CancellationToken::new(), false, false)
                .await
                .0
                .is_ok()
        );
        drop(first);
        let mut next = request(
            root.path(),
            &conversation,
            serde_json::json!([{"role":"user","text":"First"},{"role":"assistant","text":"Turn 1"},{"role":"user","text":command}]),
        );
        next.compact = true;
        let (result, events) =
            turn(&mut process, &next, CancellationToken::new(), true, false).await;
        if command == "/compact" {
            assert_eq!(
                result.unwrap(),
                ("complete".into(), "Context compacted.".into())
            );
            assert!(process.alive() && process.healthy);
            assert!(events.iter().any(
                |e| matches!(e, RunEvent::Compaction{compaction} if compaction.status == "complete")
            ));
            // It leaves what the compacted context holds as the CLI counts it, against the window
            // it compacts in, rather than the summary's size the boundary reports.
            let reading = events
                .iter()
                .rev()
                .find_map(|e| match e {
                    RunEvent::Usage { usage } => Some(usage),
                    _ => None,
                })
                .expect("a reading after the compaction");
            assert_eq!(
                (
                    reading.context_input,
                    reading.compact_window,
                    reading.compact_at,
                    reading.model.as_deref(),
                    reading.cache.is_none(),
                ),
                (
                    Some(21130),
                    Some(400000),
                    Some(367000),
                    Some("fixture-model"),
                    true
                )
            );
            let compacted = events
                .iter()
                .position(|e| matches!(e, RunEvent::Compaction{compaction} if compaction.status == "complete"))
                .unwrap();
            let measured = events
                .iter()
                .rposition(|e| matches!(e, RunEvent::Usage { usage } if usage.context_input == Some(21130)))
                .unwrap();
            assert!(measured > compacted);
            // The hook the first reply's process registered is answered by this one.
            assert!(compaction_answer(root.path())
                .unwrap()
                .contains("mcp__agent_studio__send_files"));
        } else {
            assert!(result
                .unwrap_err()
                .contains("without confirming compaction"));
            assert!(compaction_answer(root.path()).is_none());
        }
        process.kill().await;
    }
}

async fn turn(
    process: &mut crate::pool::Process,
    request: &RunRequest,
    cancel: CancellationToken,
    reused: bool,
    interrupt_after_progress: bool,
) -> (Result<(String, String), String>, Vec<RunEvent>) {
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let stop = cancel.clone();
    let channel = EventSink::new(move |event| {
        // Process startup can exceed a fixed delay under full-suite load. Wait for
        // parent output so interruption exercises the active turn, not early Stop.
        if interrupt_after_progress && matches!(event, RunEvent::Progress { .. }) {
            stop.cancel();
        }
        events.send(event).map_err(|e| e.to_string())
    });
    let mut questions = Questions::default()
        .open(&request.run_id, None, channel.clone())
        .unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(30),
        stream_turn(
            process,
            request,
            Some(&channel),
            cancel,
            Some(&mut questions),
            reused,
        ),
    )
    .await
    .expect("the turn must finish");
    drop(channel);
    let mut all = vec![];
    while let Ok(event) = received.try_recv() {
        all.push(event);
    }
    (result, all)
}

#[tokio::test]
async fn interrupt_keeps_the_process_and_the_next_reply_reuses_it() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"First"}]),
    );
    let session_id = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session_id, true, false);
    let cancel = CancellationToken::new();
    let (result, _) = turn(&mut process, &first, cancel, false, true).await;
    assert_eq!(result.unwrap().0, "cancelled");
    assert!(
        process.alive() && process.healthy,
        "an acknowledged interrupt keeps the CLI"
    );
    drop(first);
    process.turns += 1;
    process.park();
    process.claim().await;
    let second = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"First"},{"role":"assistant","text":"Turn 1"},{"role":"user","text":"Second"}]),
    );
    let session = second.native_session.as_ref().unwrap();
    assert!(session.resumed);
    assert_eq!(session.id(), session_id);
    let (result, events) = turn(&mut process, &second, CancellationToken::new(), true, false).await;
    assert_eq!(
        result.unwrap(),
        ("complete".to_string(), "Turn 2".to_string())
    );
    assert!(process.alive() && process.healthy);
    assert!(events
        .iter()
        .any(|e| matches!(e, RunEvent::Usage { usage } if usage.cost_usd == Some(0.001))));
    process.kill().await;
    assert!(!process.alive());
}

#[tokio::test]
async fn an_unconfirmed_interrupt_falls_back_to_killing_the_process() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"First"}]),
    );
    let session_id = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session_id, true, true);
    let cancel = CancellationToken::new();
    let started = std::time::Instant::now();
    let (result, _) = turn(&mut process, &first, cancel, false, true).await;
    assert_eq!(result.unwrap().0, "cancelled");
    assert!(started.elapsed() >= crate::pool::INTERRUPT_GRACE);
    assert!(!process.healthy);
    assert!(!process.alive());
}

#[tokio::test]
async fn a_completed_turn_leaves_the_process_waiting_for_input() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Only"}]),
    );
    let session_id = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session_id, false, false);
    let (result, events) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
    assert_eq!(
        result.unwrap(),
        ("complete".to_string(), "Turn 1".to_string())
    );
    assert!(process.alive() && process.healthy);
    assert!(events
        .iter()
        .any(|e| matches!(e, RunEvent::Text { text } if text == "Turn 1")));
    let reasoning: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, RunEvent::Reasoning { .. }))
        .collect();
    assert_eq!(
        reasoning.len(),
        1,
        "The full block must not duplicate its streamed text"
    );
    assert!(
        matches!(reasoning[0], RunEvent::Reasoning { id, text, revision: 1, truncated: false } if id == "msg1:0" && text == "Compare paths.")
    );
    process.kill().await;
}

/// The plans a reply told of, each with its steps.
fn plans_told(events: &[RunEvent]) -> Vec<Vec<String>> {
    let plans = events.iter().filter_map(|event| match event {
        RunEvent::Plan { plan } => Some(plan),
        _ => None,
    });
    let step = |step: &crate::protocol::plan::Step| format!("{} {}", step.title, step.status);
    plans
        .map(|plan| plan.steps.iter().map(step).collect())
        .collect()
}

/// A reply that takes up a task of the one before it has that plan whole, on the process both run on.
#[tokio::test]
async fn a_reply_goes_on_with_the_tasks_of_the_one_before_it() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let first = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Tasks made"}]),
    );
    let session = first.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    let (result, events) = turn(&mut process, &first, CancellationToken::new(), false, false).await;
    assert_eq!(result.unwrap().1, "Told.");
    let told = plans_told(&events);
    assert_eq!(told.len(), 3);
    assert_eq!(told[2], ["Read running", "Write pending"]);
    assert_eq!(process.plans.len(), 1);
    drop(first);
    process.turns += 1;
    process.park();
    process.claim().await;
    let next = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Tasks made"},{"role":"assistant","text":"Told."},{"role":"user","text":"Tasks go on"}]),
    );
    let (result, events) = turn(&mut process, &next, CancellationToken::new(), true, false).await;
    assert_eq!(result.unwrap().1, "Told.");
    assert_eq!(plans_told(&events), [["Read complete", "Write pending"]]);
    assert_eq!(
        process.plans.len(),
        1,
        "it stands for the one it went on with"
    );
    process.kill().await;
}

/// So does one on a new process, which goes on with the session: the saved chat tells of the plans before it.
#[tokio::test]
async fn a_reply_on_a_new_process_knows_the_tasks_of_those_before_it() {
    let root = tempfile::tempdir().unwrap();
    let conversation = uuid::Uuid::new_v4().to_string();
    let steps = serde_json::json!([
        {"id": "1", "title": "Read", "status": "running"},
        {"id": "2", "title": "Write", "status": "pending"},
    ]);
    let chat = serde_json::json!({"id": conversation, "settings": {}, "messages": [
        {"id": "asked", "role": "user", "blocks": []},
        {"id": "left", "role": "assistant", "status": "complete", "blocks": [],
         "plan": {"revision": 2, "steps": steps}},
    ]});
    crate::workspace_file::save_whole(
        root.path(),
        &mut Default::default(),
        serde_json::json!({"version": 3, "preferences": {}, "conversations": [chat]}),
    )
    .unwrap();
    let mut next = request(
        root.path(),
        &conversation,
        serde_json::json!([{"role":"user","text":"Tasks go on"}]),
    );
    let session = next.native_session.as_ref().unwrap().id().to_string();
    let mut process = fixture(root.path(), &session, false, false);
    process.plans = plans_before(Some(root.path()), &next).await;
    let (result, events) = turn(&mut process, &next, CancellationToken::new(), false, false).await;
    process.kill().await;
    assert_eq!(result.unwrap().1, "Told.");
    assert_eq!(plans_told(&events), [["Read complete", "Write pending"]]);
    // Another agent tells its whole plan each time.
    next.agent.provider = "codex".into();
    assert!(plans_before(Some(root.path()), &next).await.is_empty());
}

#[tokio::test]
async fn one_shot_runs_end_the_input_so_the_cli_exits_with_its_answer() {
    // Titles and chats without a conversation identity read until the CLI exits, which a
    // stream-json CLI does only at the end of its input.
    for conversation_only in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let mut request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"fixture","instructions":""},"messages":[{"role":"user","text":"Name this"}]})).unwrap();
        request.conversation_only = conversation_only;
        let mut process = fixture(root.path(), "", false, false);
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            stream_turn(
                &mut process,
                &request,
                None,
                CancellationToken::new(),
                None,
                false,
            ),
        )
        .await
        .expect("the run must end with the CLI");
        process.kill().await;
        assert_eq!(
            result.unwrap(),
            ("complete".to_string(), "Turn 1".to_string()),
            "conversation_only: {conversation_only}"
        );
    }
}

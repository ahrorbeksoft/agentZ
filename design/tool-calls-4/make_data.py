#!/usr/bin/env python3
"""Make data.js for the tool-calls-4 round from the user's own sessions, on this machine.

    python3 -I design/tool-calls-4/make_data.py [replays-dir]

replays-dir holds JSONL recordings of agents' sessions loaded again over ACP (session/load,
no prompts), one ACP message per line, named <agent>[-<thread>].jsonl (claude, devin,
antigravity). agentZ's own copy of each call comes from the data directory's transcripts.
data.js holds the user's code, commands and paths: it is gitignored and never committed.
"""

import base64, difflib, glob, json, os, re, struct, sys

REPLAYS = sys.argv[1] if len(sys.argv) > 1 else '/tmp/az-acp'
DATA = os.environ.get('AGENTZ_DATA_DIR') or os.path.expanduser('~/Library/Application Support/agentZ')
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'data.js')
HOME = os.path.expanduser('~')
MAX_TEXT, MAX_LINES = 6000, 120
# The board is local, but addresses have no place in it: every one becomes a placeholder.
ADDRESS = re.compile(r'(?<![\w.+-])[\w.+-]+@[\w-]+(\.[\w-]+)+')

# The turns each agent's run topic shows: (file, turn, first call, calls).
RUNS = {
    'claude': ('more/claude-558.jsonl', 0, 24, 16),
    'devin': ('more/devin-354.jsonl', 14, 22, 16),
    'antigravity': ('antigravity.jsonl', 7, 50, 16),
}


def agent_of(path):
    name = os.path.basename(path)
    for agent in ('claude', 'devin', 'antigravity'):
        if name.startswith(agent):
            return agent
    return None


def trim(value, limit=MAX_TEXT):
    if isinstance(value, str):
        value = ADDRESS.sub('you@example.com', value.replace(HOME, '~'))
        lines = value.split('\n')
        if len(lines) > MAX_LINES:
            value = '\n'.join(lines[:MAX_LINES]) + f'\n… {len(lines) - MAX_LINES} more lines'
        return value if len(value) <= limit else value[:limit] + '…'
    if isinstance(value, list):
        return [trim(item, limit) for item in value[:200]]
    if isinstance(value, dict):
        return {key: trim(item, limit) for key, item in value.items()}
    return value


def turns(path):
    out, current, calls, messages = [], None, {}, {}
    for line in open(path, encoding='utf-8'):
        try:
            message = json.loads(line)
        except ValueError:
            continue
        update = (message.get('params') or {}).get('update') or {}
        kind = update.get('sessionUpdate')
        if kind == 'user_message_chunk':
            if current is None or current['calls']:
                current = {'calls': []}
                out.append(current)
        elif kind in ('tool_call', 'tool_call_update'):
            if current is None:
                current = {'calls': []}
                out.append(current)
            call_id = update['toolCallId']
            if call_id not in calls:
                calls[call_id] = {}
                messages[call_id] = []
                current['calls'].append(call_id)
            messages[call_id].append(update)
            call = calls[call_id]
            for key, value in update.items():
                if key == 'sessionUpdate':
                    continue
                if key == '_meta':
                    call.setdefault('_meta', {}).update(value or {})
                elif key == 'content' and value is not None:
                    call['content'] = value
                elif value is not None:
                    call[key] = value
    return out, calls, messages


def tool_name(call):
    meta = call.get('_meta') or {}
    return (meta.get('claudeCode') or {}).get('toolName') or meta.get('cognition.ai/inferenceToolName') or call.get('name') or ''


def image_size(data):
    try:
        head = base64.b64decode(data[:64] + '=' * (-len(data[:64]) % 4))
        if head[:8] == b'\x89PNG\r\n\x1a\n':
            return struct.unpack('>II', head[16:24])
    except (ValueError, struct.error):
        pass
    return None


def diff_hunks(old, new):
    old_lines, new_lines = (old or '').split('\n'), (new or '').split('\n')
    hunks, added, removed = [], 0, 0
    for group in difflib.SequenceMatcher(None, old_lines, new_lines).get_grouped_opcodes(3):
        lines = []
        for tag, i1, i2, j1, j2 in group:
            if tag == 'equal':
                lines += [[' ', old_lines[i], i + 1, j1 + k + 1] for k, i in enumerate(range(i1, i2))]
            if tag in ('replace', 'delete'):
                lines += [['-', old_lines[i], i + 1, None] for i in range(i1, i2)]
                removed += i2 - i1
            if tag in ('replace', 'insert'):
                lines += [['+', new_lines[j], None, j + 1] for j in range(j1, j2)]
                added += j2 - j1
        hunks.append(lines[:80])
    return hunks[:6], added, removed


def content_of(call):
    parts = []
    for item in call.get('content') or []:
        kind = item.get('type')
        if kind == 'diff':
            hunks, added, removed = diff_hunks(item.get('oldText'), item.get('newText'))
            parts.append({'t': 'diff', 'path': trim(item.get('path', '')), 'new': item.get('oldText') in (None, ''),
                          'hunks': trim(hunks), 'added': added, 'removed': removed})
        elif kind == 'terminal':
            parts.append({'t': 'terminal', 'id': item.get('terminalId')})
        elif kind == 'content':
            block = item.get('content') or {}
            if block.get('type') == 'text':
                parts.append({'t': 'text', 'text': trim(block.get('text', ''))})
            elif block.get('type') == 'image':
                size = image_size(block.get('data', ''))
                parts.append({'t': 'image', 'mime': block.get('mimeType'), 'size': size, 'bytes': len(block.get('data', '')) * 3 // 4})
            elif block.get('type') == 'resource_link':
                parts.append({'t': 'link', 'uri': trim(block.get('uri', '')), 'name': block.get('name') or block.get('title')})
            elif block.get('type') == 'resource':
                resource = block.get('resource') or {}
                parts.append({'t': 'resource', 'uri': trim(resource.get('uri', '')), 'text': trim(resource.get('text', ''), 1500)})
    return parts


def lines_now(call, raw_input):
    # A read the agent sent no lines for: the file's lines as they are now, for the round's
    # "from the file now" option.
    if call.get('kind') != 'read' or call.get('content') or not isinstance(raw_input, dict):
        return None
    path = raw_input.get('file_path') or raw_input.get('Path') or ''
    if not path or re.search(r'\.(png|jpe?g|gif|webp|mov|pdf)$', path, re.I):
        return None
    if not os.path.isabs(path):
        path = os.path.join(HOME, 'projects', 'agentZ', path)
    try:
        lines = open(path, encoding='utf-8').read().split('\n')
    except (OSError, UnicodeDecodeError):
        return None
    start = int(raw_input.get('offset') or raw_input.get('StartLine') or 1)
    count = int(raw_input.get('limit') or 40)
    return {'start': start, 'total': len(lines), 'lines': trim(lines[start - 1:start - 1 + min(count, 60)])}


def stored_calls():
    found = {}

    def walk(node):
        if isinstance(node, dict):
            if 'raw_input' in node and 'kind' in node and 'id' in node and 'title' in node:
                found[node['id']] = node
            for value in node.values():
                walk(value)
        elif isinstance(node, list):
            for value in node:
                walk(value)
    for path in glob.glob(os.path.join(DATA, 'transcripts', '*.json')):
        try:
            walk(json.load(open(path, encoding='utf-8')))
        except (ValueError, OSError):
            continue
    return found


def summarize(agent, call, messages, stored):
    meta = call.get('_meta') or {}
    raw_input = call.get('rawInput') if call.get('rawInput') is not None else call.get('args')
    raw_output = call.get('rawOutput')
    exit_code = (meta.get('terminal_exit') or {}).get('exit_code')
    if exit_code is None and isinstance(raw_output, dict):
        exit_code = raw_output.get('exit_code')
    kept = stored.get(call.get('toolCallId'))
    return {
        'now_lines': lines_now(call, raw_input),
        'id': call.get('toolCallId'), 'agent': agent, 'name': tool_name(call),
        'title': trim(call.get('title') or ''), 'kind': call.get('kind'), 'status': call.get('status'),
        'input': trim(raw_input, 3000), 'output': trim(raw_output, 3000),
        'cwd': trim(meta.get('cognition.ai/cwd')), 'exit': exit_code,
        'content': content_of(call),
        'locations': [{'path': trim(l.get('path', '')), 'line': l.get('line')} for l in (call.get('locations') or [])][:4],
        'stored': kept and {
            'title': trim(kept.get('title') or ''), 'kind': kept.get('kind'), 'status': kept.get('status'),
            'text': trim(''.join(kept.get('text') or []), 3000), 'images': len(kept.get('images') or []),
            'diffs': len(kept.get('diffs') or []), 'input': bool(kept.get('raw_input')),
        },
        'acp': trim([{key: value for key, value in message.items()} for message in messages][:6], 1200),
    }


def category(agent, call):
    name, title, kind = tool_name(call), call.get('title') or '', call.get('kind')
    raw = call.get('rawInput') or call.get('args') or {}
    text = ''.join((c.get('content') or {}).get('text', '') for c in call.get('content') or [] if c.get('type') == 'content')
    has_image = any((c.get('content') or {}).get('type') == 'image' for c in call.get('content') or [])
    command = raw.get('command') or raw.get('CommandLine') or '' if isinstance(raw, dict) else ''
    if name.startswith('mcp__') or title.startswith(('agentz:', 'Calling ', 'Called ', 'MCP Tool')) or name in ('mcp_call_tool', 'call_mcp_tool'):
        return 'mcp: ' + ('with links' if any((c.get('content') or {}).get('type') == 'resource_link' for c in call.get('content') or []) else 'agentZ tool')
    if kind == 'execute' or name in ('Bash', 'exec', 'run_command'):
        if title == 'Terminal' and not raw:
            return 'command: dropped before it ran'
        if title.startswith('Read lines'):
            return 'read: lines by sed'
        if '<<' in command or '\n' in command.strip():
            return 'command: a script'
        if command.startswith('cd '):
            return 'command: starts with cd'
        if command.startswith('ssh ') or ' ssh ' in command[:40]:
            return 'command: over ssh'
        exit_code = (call.get('_meta') or {}).get('terminal_exit', {}).get('exit_code') if isinstance((call.get('_meta') or {}).get('terminal_exit'), dict) else None
        if isinstance(call.get('rawOutput'), dict):
            exit_code = call['rawOutput'].get('exit_code')
        if call.get('status') == 'failed' or (exit_code not in (None, 0)) or text.lstrip('`\n').startswith('Exit code'):
            return 'command: failed'
        if not text.strip('`\n '):
            return 'command: no output'
        if isinstance(raw, dict) and (raw.get('description') or raw.get('toolSummary')):
            return 'command: with a description'
        return 'command: plain'
    if name in ('Read', 'read', 'read_file') or kind == 'read':
        if has_image:
            return 'read: an image'
        if text.startswith('Partial read'):
            return 'read: a partial read'
        if re.fullmatch(r'\s*\d+ lines?( \(truncated\))?\s*', text):
            return 'read: only a line count'
        if not text:
            return 'read: nothing sent'
        return 'read: a file'
    if kind == 'edit' or name in ('Write', 'Edit', 'edit', 'write', 'edit_file', 'write_file'):
        diffs = [c for c in call.get('content') or [] if c.get('type') == 'diff']
        if not diffs:
            return 'edit: no diff'
        if len(diffs) > 1:
            return 'edit: several hunks'
        if not diffs[0].get('oldText'):
            return 'edit: a new file'
        return 'edit: one change'
    if name in ('grep', 'find_file_by_name', 'Grep', 'Glob') or kind == 'search':
        return 'search: ' + ('web' if name == 'search_web' or 'Web' in title else 'with results' if text else 'no results sent')
    if name == 'get_output' or title == 'Read shell':
        return 'shell: read'
    if name == 'kill_shell' or title == 'Kill shell':
        return 'shell: stopped'
    if title.startswith('Wrote to'):
        return 'shell: typed into'
    if title.startswith('Ran hook'):
        return 'hook'
    if name in ('todo_write', 'TodoWrite', 'update_steps'):
        return 'plan: to-dos'
    if name in ('ToolSearch',):
        return 'tools: ToolSearch'
    if name in ('Skill',) or title.startswith(('Invoked skill', 'Load skill')):
        return 'skill'
    if name in ('TaskStop', 'manage_task'):
        return 'other: task stop'
    return 'other: ' + (name or title[:20])


def agent_of_stored(call):
    # Told apart by ids and title styles, as one thread can hold several agents.
    title, raw = call.get('title') or '', call.get('raw_input') or ''
    if call['id'].startswith(('toolu_', 'subagent:')):
        return 'claude'
    if title.startswith(('File ', 'Run ', 'MCP Tool', 'Running ')) or any(
            key in raw for key in ('"CommandLine"', '"Path"', '"ServerName"', '"start_line"', '"steps"')):
        return 'antigravity'
    return 'devin'


def parsed_input(raw):
    # agentZ stores the input as the fenced JSON it shows.
    raw = re.sub(r'^```\w*\n|\n```$', '', (raw or '').strip())
    try:
        return json.loads(raw) if raw else None
    except ValueError:
        return raw


def stored_name(agent, call, raw):
    title, kind = call.get('title') or '', call.get('kind')
    keys = set(raw) if isinstance(raw, dict) else set()
    if call['id'].startswith('subagent:'):
        return 'Agent (subagent)'
    if title.startswith('Listed MCP tools'):
        return 'ListMcpTools' if agent == 'claude' else 'mcp_list_tools'
    # MCP calls are named per tool, so every one of agentZ's tools an agent used shows.
    mcp = re.match(r'(?:agentz: |Called )(\w+)', title)
    if mcp and (title.startswith('agentz: ') or ' from ' in title):
        return ('mcp__agentz__' if agent == 'claude' else 'mcp_call_tool · ') + mcp.group(1)
    if agent == 'claude':
        if title.startswith('Workflow'):
            return 'Workflow'
        if 'shell_id' in keys:
            return 'BashOutput' if title == 'Read shell' else 'KillShell'
        if title.startswith(('agentz', 'mcp__')) or keys & {'taskId', 'taskIds', 'threadId', 'tasks'}:
            return 'mcp__agentz__*'
        if kind == 'edit':
            return 'Write' if title.startswith('Write') else 'Edit'
        if kind == 'fetch':
            return 'WebSearch' if title.startswith('Search') else 'WebFetch'
        named = {'execute': 'Bash', 'read': 'Read', 'search': 'Grep', 'think': 'TodoWrite'}
        if kind in named:
            return named[kind]
        if 'questions' in keys:
            return 'AskUserQuestion'
        if 'skill' in keys or title.startswith(('Load skill', 'Invoked skill')):
            return 'Skill'
        if re.fullmatch(r'[A-Z][A-Za-z]+', title):
            return title
        return 'other (' + ', '.join(sorted(keys)[:3]) + ')' if keys else 'other'
    if agent == 'devin':
        for prefix, name in [('Read shell', 'get_output'), ('Kill shell', 'kill_shell'), ('Wrote to', 'write_shell'),
                             ('Ran hook', 'hook'), ('Updated todo', 'todo_write'), ('Calling ', 'mcp_call_tool'),
                             ('Listed MCP', 'mcp_list_tools'), ('Find files', 'find_file_by_name'),
                             ('Search for', 'grep'), ('Invoked skill', 'skill')]:
            if title.startswith(prefix):
                return name
        if title.startswith('agentz_') or keys == {'arguments'}:
            return 'mcp_call_tool · ' + title.split()[0]
        return {'read': 'read', 'execute': 'exec', 'edit': 'edit', 'search': 'grep', 'fetch': 'web_search'}.get(kind, kind or 'other')
    if 'ServerName' in keys or title.startswith('MCP Tool'):
        return 'call_mcp_tool · ' + str(raw.get('ToolName') or raw.get('Name') or '?') if isinstance(raw, dict) else 'call_mcp_tool'
    if 'CommandLine' in keys:
        return 'run_command'
    if kind == 'read':
        return 'read_file'
    if keys & {'Edits', 'Target', 'TargetFile'} or title.startswith('Running edit_file'):
        return 'edit_file'
    if 'Overwrite' in keys:
        return 'write_file'
    if 'steps' in keys:
        return 'update_steps'
    if kind == 'search':
        return 'search_web'
    match = re.match(r'Run (\w+)', title)
    return match.group(1) if match else kind or 'other'


def as_acp(call, name, raw):
    # agentZ's stored copy put back in ACP's shape, for a call no replay recorded.
    content = [{'type': 'content', 'content': {'type': 'text', 'text': text}} for text in call.get('text') or [] if text]
    content += [{'type': 'diff', 'path': d.get('path'), 'oldText': d.get('old_text'), 'newText': d.get('new_text')}
                for d in call.get('diffs') or []]
    content += [{'type': 'content', 'content': {'type': 'image', 'data': ''}} for _ in call.get('images') or []]
    content += [{'type': 'terminal', 'terminalId': str(t)} for t in call.get('terminals') or []]
    locations = [{'path': l} if isinstance(l, str) else l for l in call.get('locations') or []]
    return {'toolCallId': call['id'], 'name': name, 'title': call.get('title'), 'kind': call.get('kind'),
            'status': call.get('status'), 'rawInput': raw, 'content': content, 'locations': locations}


def every_call(stored, replayed, replay_counts):
    # Every tool each agent ever called and each way it came, from agentZ's copies of every
    # thread; where a replay recorded that way, its exact ACP messages stand in.
    every = {}
    for call in stored.values():
        agent = agent_of_stored(call)
        raw = parsed_input(call.get('raw_input'))
        name = stored_name(agent, call, raw)
        acp = as_acp(call, name, raw)
        variant = category(agent, acp)
        entry = every.setdefault(agent, {}).setdefault(name, {}).setdefault(variant, {'count': 0, 'sample': None})
        entry['count'] += 1
        if entry['sample'] is None:
            replay = replayed.get((agent, variant))
            if replay and tool_name(replay[1]) in (name, ''):
                entry['sample'] = summarize(agent, replay[1], replay[2], stored)
            else:
                entry['sample'] = summarize(agent, acp, [], stored)
                entry['sample']['from_copy'] = True
            entry['sample']['name'] = entry['sample']['name'] or name
    # Calls agentZ keeps no copy of (hooks, to-do lists) are known only from the replays.
    for (agent, variant), (_, call, messages) in replayed.items():
        tools = every.setdefault(agent, {})
        if not any(variant in variants for variants in tools.values()):
            name = tool_name(call) or variant.split(': ')[0]
            tools.setdefault(name, {})[variant] = {'count': replay_counts[(agent, variant)], 'sample': summarize(agent, call, messages, stored), 'not_kept': True}
    return every


def main():
    stored = stored_calls()
    samples, runs, replayed, replay_counts = {}, {}, {}, {}
    for path in sorted(glob.glob(os.path.join(REPLAYS, '*.jsonl')) + glob.glob(os.path.join(REPLAYS, 'more', '*.jsonl'))):
        agent = agent_of(path)
        if not agent:
            continue
        found_turns, calls, messages = turns(path)
        relative = os.path.relpath(path, REPLAYS)
        for index, turn in enumerate(found_turns):
            for call_id in turn['calls']:
                call = calls[call_id]
                bucket = samples.setdefault(agent, {}).setdefault(category(agent, call), [])
                if len(bucket) < 4:
                    bucket.append(summarize(agent, call, messages[call_id], stored))
                replayed.setdefault((agent, category(agent, call)), (call_id, calls[call_id], messages[call_id]))
                replay_counts[(agent, category(agent, call))] = replay_counts.get((agent, category(agent, call)), 0) + 1
            if RUNS.get(agent, ('',))[0] == relative and RUNS[agent][1] == index:
                _, _, start, count = RUNS[agent]
                runs[agent] = [summarize(agent, calls[i], messages[i], stored) for i in turn['calls'][start:start + count]]
    every = every_call(stored, replayed, replay_counts)
    with open(OUT, 'w', encoding='utf-8') as file:
        file.write('// Made by make_data.py from the user\'s own sessions. Private: gitignored.\n')
        file.write('const DATA = ' + json.dumps({'samples': samples, 'runs': runs, 'every': every}, ensure_ascii=False) + ';\n')
    for agent, tools in every.items():
        print(agent, {name: [sum(v['count'] for v in variants.values()), len(variants)] for name, variants in
                      sorted(tools.items(), key=lambda kv: -sum(v['count'] for v in kv[1].values()))})
    print({agent: len(items) for agent, items in runs.items()}, os.path.getsize(OUT) // 1024, 'KB')


main()

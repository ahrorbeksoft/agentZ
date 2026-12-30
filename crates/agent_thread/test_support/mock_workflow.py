"""The mock's `workflow [seconds] [delay]` prompt: a run of Claude's Workflow tool, as Claude Code
writes it down in the agent's home and Claude Agent tells of it. Three agents over two phases,
each at work for that many seconds: `look:cart` reads a file and answers in words,
`look:pay route` in fields, and `disprove:cart` fails. The first start `delay` seconds after the launch."""
import json
import os
import time

SCRIPT = """export const meta = {
  name: 'final-look',
  description: 'Look over the checkout from two sides, then disprove what was found',
  phases: [
    { title: 'Look', detail: 'two readers' },
    { title: 'Disprove' },
  ],
}
phase('Look')
"""
HARNESS = ("[Workflow harness — computed task] The task text below was computed at runtime by a "
           "workflow script. The computed task text follows:\n  ")
AGENTS = [
    ("a1", "look:cart", "Look", "Read the cart.\n  Say what's wrong with it.",
     "The cart drops the discount."),
    ("a2", "look:pay route", "Look", "Read the pay route.",
     {"summary": "The pay route is fine.", "files_read": ["src/pay.ts", "src/cart.ts"],
      "is_safe": True}),
    ("a3", "disprove:cart", "Disprove", "Disprove that the cart drops the discount.", None),
]


def append(path, line):
    with open(path, "a") as file:
        file.write(json.dumps(line) + "\n")


def folder(home, session_id):
    return os.path.join(home, "projects", "mock", session_id)


def launch(home, session_id):
    """Makes the run's folder, and gives what the tool answers."""
    run = os.path.join(folder(home, session_id), "subagents", "workflows", "wf_mock-1")
    os.makedirs(run, exist_ok=True)
    append(os.path.join(run, "journal.jsonl"), {"type": "launched", "inputSha256": "0"})
    return ("Workflow launched in background. Task ID: w1\n"
            "Summary: Look over the checkout\n"
            f"Transcript dir: {run}\n"
            "Script file: /nowhere/final-look.js")


def report(states, seconds):
    """Claude Agent's Markdown for a run whose agents stand as `states` says."""
    lines = ["Look over the checkout from two sides, then disprove what was found",
             "1,200 tokens · 3 tool calls · 2s"]
    for phase in ["Look", "Disprove"]:
        agents = [f"- {label}: {states[agent]} · 400 tokens · 1 tool calls · {seconds}s"
                  for agent, label, in_phase, _, _ in AGENTS
                  if in_phase == phase and agent in states]
        lines.append("\n".join([f"**{phase}**", *(agents or ["- not started"])]))
    return "\n\n".join(lines)


def run(home, session_id, seconds, tell, stop, delay=0):
    """Runs its agents, one phase after another, and says how it goes through `tell`."""
    base = folder(home, session_id)
    path = os.path.join(base, "subagents", "workflows", "wf_mock-1")
    journal = os.path.join(path, "journal.jsonl")
    states = {}

    def say(agent, kind, message):
        append(os.path.join(path, f"agent-{agent}.jsonl"),
               {"type": kind, "isSidechain": True, "agentId": agent,
                "uuid": f"{agent}-{time.monotonic_ns()}", "message": message})

    stop.wait(delay)
    for phase in ["Look", "Disprove"]:
        agents = [agent for agent in AGENTS if agent[2] == phase]
        for agent, label, _, prompt, _ in agents:
            append(journal, {"type": "started", "key": f"v2:{agent}", "agentId": agent,
                             "label": label, "phase": phase})
            say(agent, "user", {"role": "user", "content": HARNESS + prompt})
            say(agent, "assistant", {"id": f"m-{agent}-1", "role": "assistant", "content": [
                {"type": "tool_use", "id": f"read-{agent}", "name": "Read",
                 "input": {"file_path": "/shop/src/cart.ts"}}]})
            states[agent] = "running"
        tell(report(states, 1), False)
        if stop.wait(seconds):
            break
        for agent, _, _, _, result in agents:
            say(agent, "user", {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": f"read-{agent}",
                 "content": "export const total = 0;"}]})
            if isinstance(result, str):
                say(agent, "assistant", {"id": f"m-{agent}-2", "role": "assistant",
                                         "content": [{"type": "text", "text": result}]})
            elif result:
                say(agent, "assistant", {"id": f"m-{agent}-2", "role": "assistant", "content": [
                    {"type": "tool_use", "id": f"give-{agent}", "name": "StructuredOutput",
                     "input": result}]})
                say(agent, "user", {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": f"give-{agent}",
                     "content": "Structured output provided successfully"}]})
            if result:
                append(journal, {"type": "result", "key": f"v2:{agent}", "agentId": agent,
                                 "result": result})
            states[agent] = "done" if result else "error"
        tell(report(states, 2), False)
    os.makedirs(os.path.join(base, "workflows"), exist_ok=True)
    with open(os.path.join(base, "workflows", "wf_mock-1.json"), "w") as file:
        json.dump({"runId": "wf_mock-1", "status": "completed", "workflowProgress": [
            {"type": "workflow_agent", "agentId": agent, "state": state}
            for agent, state in states.items()]}, file)
    tell(report(states, 2), True)

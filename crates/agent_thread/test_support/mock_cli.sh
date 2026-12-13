#!/bin/sh
# The mock agent's CLI, as `claude` is Claude Agent's (design/skills-sharing topic 4 A):
# agentZ runs it in a terminal thread on an agentZ account of the mock.
exec python3 "$(dirname "$0")/mock_agent.py" --cli

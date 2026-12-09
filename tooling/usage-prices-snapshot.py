#!/usr/bin/env python3
"""Writes the prices built into agentz-server (crates/agentz_server/src/usage_history/
prices-snapshot.json): LiteLLM's published list, cut to the makers whose models agentZ's
agents run (Anthropic, OpenAI, xAI, Google) and to each entry's prices, as the server saves
the list it fetches. Run at each release:

    python3 tooling/usage-prices-snapshot.py [litellm.json]

With no file, it fetches the list.
"""

import json
import os
import sys
import time
import urllib.request

URL = ("https://raw.githubusercontent.com/BerriAI/litellm/main/"
       "model_prices_and_context_window.json")
PROVIDERS = {"anthropic", "openai", "xai", "gemini"}
OUTPUT = os.path.join(os.path.dirname(__file__), "..", "crates", "agentz_server", "src",
                      "usage_history", "prices-snapshot.json")


def prices_only(entry):
    # As the server's `price_list::prices_only` keeps them.
    return {field: value for field, value in entry.items()
            if (("cost_per_token" in field or field.startswith("cache_"))
                and isinstance(value, (int, float)) and not isinstance(value, bool))
            or field == "provider_specific_entry"}


def main():
    if len(sys.argv) > 1:
        with open(sys.argv[1]) as file:
            document = json.load(file)
    else:
        with urllib.request.urlopen(URL, timeout=60) as response:
            document = json.load(response)
    prices = {}
    for name, entry in sorted(document.items()):
        if not isinstance(entry, dict) or entry.get("litellm_provider") not in PROVIDERS:
            continue
        kept = prices_only(entry)
        if "input_cost_per_token" in kept and "output_cost_per_token" in kept:
            prices[name] = kept
    lines = [f"  {json.dumps(name)}: {json.dumps(entry, sort_keys=True)}"
             for name, entry in prices.items()]
    fetched_at = {"secs_since_epoch": int(time.time()), "nanos_since_epoch": 0}
    with open(OUTPUT, "w") as file:
        file.write('{"fetched_at": ' + json.dumps(fetched_at) + ', "prices": {\n')
        file.write(",\n".join(lines))
        file.write("\n}}\n")
    print(f"{len(prices)} models written to {os.path.normpath(OUTPUT)}")


if __name__ == "__main__":
    main()

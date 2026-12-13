"""A catalog of models for mock_agent.py's MOCK_MODELS_FILE, as Devin's `model` option.

The file holds an ACP `model` select's `options` as they came in `session/new` —
[{"value": …, "name": …, "_meta": …}] — in one of three shapes: the options array
itself, {"options": …, "efforts": {…}, "speeds": {…}}, or a whole recorded session/new
result ({"configOptions": …}), whose model option it reads. `efforts` and `speeds` map
a value prefix to the Thinking and Speed choices that model offers, as Devin's choices
depend on the model; a fusion value looks its lead part up. The longest matching
prefix wins; a model with none gets low…max Thinking and no Speed row.
`test_support/devin_models.json` is Devin's list, trimmed.

A model switch resets Thinking to the effort the value (or a fusion value's lead)
ends in, as Devin does: `claude-opus-5-5-medium` starts Thinking at medium whatever it
was before. Speed keeps its choice while the model offers it, else resets to the
first.
"""

import json

EFFORTS = ("none", "low", "medium", "high", "xhigh", "max")
OPTION_NAMES = {"xhigh": "XHigh", "ultrafast": "Ultrafast"}
DEFAULT_EFFORTS = ["low", "medium", "high", "max"]


def lead_of(value):
    """A fusion value's lead part, else the value."""
    if value.startswith("fusion-") and "-sidekick-" in value:
        return value[len("fusion-"):].split("-sidekick-")[0]
    return value


def starts_at(value):
    """The effort a model id ends in: swe-2-high → high, swe-2-medium-priority → medium."""
    id = lead_of(value)
    for suffix in ("-priority", "-1m"):
        if id.endswith(suffix):
            id = id[:-len(suffix)]
    for effort in EFFORTS:
        if id.endswith("-" + effort):
            return effort
    return None


def option(value):
    return {"value": value, "name": OPTION_NAMES.get(value, value.capitalize())}


class ModelCatalog:
    def __init__(self, path):
        with open(path) as file:
            data = json.load(file)
        if isinstance(data, dict) and "configOptions" in data:
            # A recorded session/new answer: the model select out of its configOptions,
            # with the session's choices as they came. The current model's own Thinking
            # and Speed rows seed its prefix entries, as the recording says what it offers.
            by_id = {opt.get("id"): opt for opt in data["configOptions"]}
            self._options = by_id.get("model", {}).get("options", [])
            self._efforts = dict(data.get("efforts", {}))
            self._speeds = dict(data.get("speeds", {}))
            self._current = {
                key: by_id.get(key, {}).get("currentValue")
                for key in ("model", "thought_level", "speed")
            }
            current = self._current.get("model")
            if current:
                thought = by_id.get("thought_level", {}).get("options")
                if thought:
                    self._efforts.setdefault(current, [o["value"] for o in thought])
                speed = by_id.get("speed", {}).get("options")
                if speed:
                    self._speeds.setdefault(current, [o["value"] for o in speed])
        elif isinstance(data, dict):
            self._options = data["options"]
            self._efforts = data.get("efforts", {})
            self._speeds = data.get("speeds", {})
            self._current = {"model": data.get("currentValue")}
        else:
            self._options = data
            self._efforts = {}
            self._speeds = {}
            self._current = {}

    def options(self):
        return self._options

    def _offered(self, mapping, value):
        key = lead_of(value)
        for prefix in sorted(mapping, key=len, reverse=True):
            if key.startswith(prefix):
                return mapping[prefix]
        return None

    def efforts(self, value):
        return self._offered(self._efforts, value) or DEFAULT_EFFORTS

    def speeds(self, value):
        return self._offered(self._speeds, value)

    def effort_options(self, value):
        return [option(effort) for effort in self.efforts(value)]

    def speed_options(self, value):
        return [option(speed) for speed in self.speeds(value) or []]

    def seed(self, settings):
        """The session's starting model, Thinking and Speed."""
        if self._options:
            settings["model"] = self._current.get("model") or self._options[0]["value"]
        offered = self.efforts(settings["model"])
        effort = self._current.get("thought_level") or starts_at(settings["model"])
        settings["thought_level"] = effort if effort in offered else offered[0]
        speeds = self.speeds(settings["model"])
        settings["speed"] = self._current.get("speed") or (speeds or [None])[0]

    def apply_model(self, settings, value):
        """A model switch: Thinking resets to the effort the new value starts on."""
        settings["model"] = value
        effort = starts_at(value)
        offered = self.efforts(value)
        settings["thought_level"] = (
            effort if effort in offered
            else settings.get("thought_level") if settings.get("thought_level") in offered
            else offered[0])
        speeds = self.speeds(value)
        settings["speed"] = (settings.get("speed") if settings.get("speed") in (speeds or [])
                             else (speeds or [None])[0])

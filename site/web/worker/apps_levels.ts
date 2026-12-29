// What a connected app may do, in one table: the page the user allows it on shows these, the
// database keeps the id, and a machine's server has the same ids in its own table
// (`agentz_server`'s `server/tools/connected_apps.rs`), by which it decides on every call.

export interface Level {
  id: string;
  name: string;
  /** What the page says under the name. */
  says: string;
  /** What the page warns of once it's picked. */
  warns: string | null;
}

export const LEVELS: readonly Level[] = [
  {
    id: "read",
    name: "Read only",
    says:
      "Sees your projects, conversations, changes and settings, and any secrets in them. " +
      "Changes nothing.",
    warns: null,
  },
  {
    id: "full",
    name: "Full access",
    says:
      "Starts and messages threads, runs commands and changes settings, as agentZ’s own agents " +
      "do. It can do anything you can on your machines.",
    warns:
      "A web page it reads could talk it into running something. What it sets up stays after " +
      "you remove it.",
  },
];

export function levelOf(id: unknown): Level | null {
  return LEVELS.find((level) => level.id === id) ?? null;
}

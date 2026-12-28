import type { Entry } from "./browse";
import type { Goal } from "./dialogs";
import type { Engine, Look, Player, ServerList, Settings } from "./engine";
import type { Installation } from "./installed";
import type { Pictures } from "./pictures";

export type Page = "servers" | "modules" | "settings";

/** What the window offers to its pages. */
export interface Context {
  readonly engine: Engine;
  readonly look: Look;
  readonly player: Player;
  readonly installation: Installation;
  readonly pictures: Pictures;
  /** `null` until the first answer. */
  readonly list: ServerList | null;
  readonly entries: Entry[];
  go(page: Page): void;
  play(goal: Goal): void;
  /** Offers these modules for download. */
  offer(names: string[]): void;
  /** Reads the servers again. */
  refresh(): Promise<void>;
  /** Saves a part of the settings, and fails with a `Problem`. */
  change(settings: Partial<Settings>): Promise<void>;
  /** Shows the words, and then what has changed. */
  showPhrase(): Promise<void>;
}

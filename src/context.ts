import type { Entry } from "./browse";
import type { Goal } from "./dialogs";
import type { Engine, Look, NewLauncher, Player, ServerList, Settings, Version } from "./engine";
import type { Installation } from "./installed";
import type { Pictures } from "./pictures";

export type Page = "servers" | "modules" | "settings";

/** What is known about newer versions of the launcher. */
export interface Newer {
  isLooking: boolean;
  /** The last look has failed. */
  hasFailed: boolean;
  /** When the last answer came. */
  at: Date | null;
  update: NewLauncher | null;
}

/** What the window offers to its pages. */
export interface Context {
  readonly engine: Engine;
  readonly look: Look;
  readonly player: Player;
  readonly version: Version;
  readonly newer: Readonly<Newer>;
  readonly installation: Installation;
  readonly pictures: Pictures;
  /** `null` until the first answer. */
  readonly list: ServerList | null;
  readonly entries: Entry[];
  go(page: Page): void;
  play(goal: Goal): void;
  /** Offers these modules for download. */
  offer(names: string[]): void;
  /** Shows the compatibility layers that can be downloaded, and the player chooses. */
  offerLayers(): void;
  /** Offers newer versions of the layers that the launcher has downloaded. */
  offerLayerUpdates(): void;
  /** Reads the servers again. */
  refresh(): Promise<void>;
  lookForUpdate(): Promise<void>;
  /** Asks the player whether to install the newer version that was found. */
  showUpdate(): void;
  /** Saves a part of the settings, and fails with a `Problem`. */
  change(settings: Partial<Settings>): Promise<void>;
  /** Shows the words, and then what has changed. */
  showPhrase(): Promise<void>;
}

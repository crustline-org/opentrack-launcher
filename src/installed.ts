// What was found on this computer. Several pages show it, and one search finds
// everything.
import type { Engine, Installed, Look } from "./engine";

const NOTHING: Installed = { games: [], layers: [], layer_updates: [], clients: [], is_complete: false };

export class Installation {
  found = NOTHING;
  isSearching = true;
  /** Called after every change. */
  onChange = () => {};

  constructor(
    private readonly engine: Engine,
    private readonly look: Look,
  ) {}

  /** Shows what is known, and looks through the disks only if something is missing. */
  async start() {
    await this.read(false);
    if (!this.found.is_complete) await this.search();
  }

  /** Looks through the disks. */
  async search() {
    this.isSearching = true;
    this.onChange();
    await this.read(true);
  }

  /** After the settings have changed. */
  async reload() {
    await this.read(false);
  }

  private async read(search: boolean) {
    const isFirst = this.found === NOTHING;
    this.found = await this.engine.installed(search).catch(() => this.found);
    if (search || (isFirst && this.found.is_complete)) this.isSearching = false;
    this.onChange();
  }

  /** The module for servers of this game, if they need one. */
  clientFor(game: string): { name: string; file: string | null } | null {
    const client = this.look.clients.find((client) => client.game === game);
    return client ? { name: client.name, file: this.files(client.name)[0] ?? null } : null;
  }

  /** The launcher offers this module for download when it is needed. */
  hasDownload(name: string): boolean {
    return this.look.clients.some((client) => client.name === name && client.has_download);
  }

  /** The name of the module that is needed for this game and that only the player can bring. */
  missing(game: string): string | null {
    const client = this.clientFor(game);
    if (client && this.hasDownload(client.name)) return null;
    return client && client.file === null && !this.isSearching ? client.name : null;
  }

  /** The modules that are not here and that the launcher can download. */
  toDownload(): string[] {
    if (this.isSearching) return [];
    return this.look.clients.filter(({ name, has_download }) => has_download && !this.files(name).length).map(({ name }) => name);
  }

  /** The compatibility layers that are not here and that the launcher can download. */
  layersToDownload(): string[] {
    if (this.isSearching) return [];
    const isHere = (name: string) => this.found.layers.some((layer) => layer.name === name && layer.is_ready);
    return this.look.layers.filter(({ name, has_download }) => has_download && !isHere(name)).map(({ name }) => name);
  }

  layerUpdate(name: string): string | null {
    return this.found.layer_updates.find((update) => update.name === name)?.version ?? null;
  }

  files(name: string): string[] {
    return this.found.clients.find((client) => client.name === name)?.files ?? [];
  }

  isDownloaded(name: string): boolean {
    return this.found.clients.some((client) => client.name === name && client.is_downloaded);
  }

  get game() {
    return this.found.games.find(({ is_chosen }) => is_chosen) ?? null;
  }

  get layer() {
    return this.found.layers.find(({ is_chosen, is_ready }) => is_chosen && is_ready) ?? null;
  }
}

/** Folder of a file, on Windows and elsewhere. */
export const folder = (file: string) => file.replace(/[\\/][^\\/]*$/, "");

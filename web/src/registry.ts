// Reads the format and command registries of the app, so the docs can't disagree with it. If their
// Rust code changes shape, the build of the site fails instead of showing a shorter list.
import commandSource from '../../crates/core/src/commands.rs?raw';
import formatSource from '../../crates/core/src/formats.rs?raw';

export type Kind = 'Video' | 'Audio' | 'Picture';

export interface Format {
  name: string;
  kind: Kind;
  core: string[];
  extended: string[];
}

export interface Shortcut {
  name: string;
  keys: string[];
  /** Counts only while a picture is larger than the window. */
  zoomed: boolean;
}

const words = (list: string) => [...list.matchAll(/"([^"]+)"/g)].map((match) => match[1]);

function complete<T>(found: T[], expected: number, what: string): T[] {
  if (found.length === 0 || found.length !== expected) {
    throw new Error(`Read ${found.length} of ${expected} ${what}. Update src/registry.ts.`);
  }
  return found;
}

const count = (source: string, pattern: RegExp) => [...source.matchAll(pattern)].length;

export const formats: Format[] = complete(
  [
    ...formatSource.matchAll(
      /^ {4}format\("([^"]+)", (Video|Audio|Picture), &\[([^\]]*)\], &\[([^\]]*)\]/gm,
    ),
  ].map(([, name, kind, core, extended]) => ({
    name,
    kind: kind as Kind,
    core: words(core),
    extended: words(extended),
  })),
  count(formatSource, /^ {4}format\("/gm),
  'formats',
);

export const playlists = words(
  complete(
    [...formatSource.matchAll(/^pub const PLAYLISTS: &\[&str\] = &\[([^\]]*)\];/gm)],
    1,
    'lists of playlist endings',
  )[0][1],
);

function keyName(key: string): string {
  const letter = key.match(/^Letter\('(.)'\)$/);
  if (letter) return letter[1].toUpperCase();
  const number = key.match(/^Function\((\d+)\)$/);
  if (number) return `F${number[1]}`;
  return key.replace(/(?<=[a-z])(?=[A-Z])/, ' ');
}

const commands = complete(
  [...commandSource.matchAll(/^ {8}name: "([^"]+)",\s+shortcuts: &\[([^\]]*)\]/gm)],
  count(commandSource, /^ {4}Entry \{/gm),
  'commands',
);

export const shortcuts: Shortcut[] = commands.flatMap(([, name, list]) => {
  const found = [
    ...list.matchAll(/(plain|primary|zoomed|shifted)\(Key::(\w+(?:\((?:'.'|\d+)\))?)\)/g),
  ].map(([, how, key]) => ({ how, key: (how === 'shifted' ? 'Shift+' : '') + keyName(key) }));
  // Some commands have no shortcut.
  if (list.trim() === '') return [];
  complete(found, count(list, /Key::/g), `shortcuts of "${name}"`);
  return [toShortcut(name, found)];
});

function toShortcut(name: string, found: { how: string; key: string }[]): Shortcut {
  // Some commands also work with Ctrl, out of habit from browsers. The shorter way is enough here.
  const short = found.filter(({ how }) => how !== 'primary');
  const keys = short.length
    ? short.map(({ key }) => key)
    : found.map(({ key }) => `Ctrl+${key}`);
  return { name, keys, zoomed: found[0].how === 'zoomed' };
}

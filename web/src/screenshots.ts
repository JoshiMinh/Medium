// Copyright © 2026 StackBase Inc. SPDX-License-Identifier: GPL-3.0-only
// The screenshots that are there, by file name without its ending.
import type { ImageMetadata } from 'astro';

const files = import.meta.glob<ImageMetadata>('./assets/screenshots/*.{png,jpg,jpeg,webp}', {
  eager: true,
  import: 'default',
});

export function screenshot(name: string): ImageMetadata | undefined {
  const path = Object.keys(files).find((file) => file.split('/').pop()!.split('.')[0] === name);
  return path ? files[path] : undefined;
}

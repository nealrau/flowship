/*
 * Every name and URL on the site comes from brand.json, so renaming the app or
 * moving the repository stays a one-commit change.
 */
import brandJson from '../../../brand.json';

export const brand = brandJson;

const repoUrl = `https://github.com/${brand.repo}`;

export const links = {
  source: repoUrl,
  releases: `${repoUrl}/releases`,
  issues: `${repoUrl}/issues`,
  license: `${repoUrl}#license`,
  /** Stable channel: the latest release built from the master branch. */
  macDmg: `${repoUrl}/releases/latest/download/${brand.name}-mac-arm64.dmg`,
  /** Experimental Windows build from the same release. */
  windowsSetup: `${repoUrl}/releases/latest/download/${brand.name}-windows-x64-setup.exe`,
  /** Dev channel: prereleases built from every push to the dev branch. */
  devReleases: `${repoUrl}/releases?q=dev&expanded=true`,
  clone: `${repoUrl}.git`,
} as const;

export const files = {
  dmg: `${brand.name}-mac-arm64.dmg`,
  app: `/Applications/${brand.name}.app`,
} as const;

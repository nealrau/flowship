/*
 * Every name and URL on the site comes from brand.json, so renaming the app or
 * moving the repository stays a one-commit change.
 */
import brandJson from '../../../brand.json';
import { premiumRouteSentence } from '@ui/lib/premium-route';

export const brand = brandJson;

/** FlowShip's names for the models it runs (L42), each with the real model it runs on. */
export const models = brandJson.models;

/**
 * Said wherever Premium is offered (L51): the real models, their maker, and every company a
 * task's request passes through on the way, from brand.json.
 */
export const premiumRoute = premiumRouteSentence(brandJson.models);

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
  /** Docs in the repository, as they stand on the stable branch. */
  mcpDocs: `${repoUrl}/blob/${brand.channels.stable.branch}/docs/mcp.md`,
  /** The privacy policy and the terms, as pages of this site (docs/privacy.md and docs/terms.md, read at build time). */
  privacy: '/privacy',
  terms: '/terms',
} as const;

/**
 * FlowShip's cloud service (accounts and Premium). The same address the app is built with
 * (FLOWSHIP_CLOUD_URL in the release workflows). VITE_CLOUD_URL points a build at another one.
 */
export const CLOUD_URL = 'https://api.flowship.figmentimaginative.com';

export const files = {
  dmg: `${brand.name}-mac-arm64.dmg`,
  app: `/Applications/${brand.name}.app`,
} as const;

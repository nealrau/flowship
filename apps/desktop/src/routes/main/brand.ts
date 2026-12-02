/*
 * The app's name, the assistant's name and the repository come from
 * brand.json, so renaming FlowShip or Flow stays a one-file change.
 */
import brandJson from '../../../../../brand.json';

export const brand = brandJson;

/** The public repository, for the About section and the GitHub link. */
export const repoUrl = `https://github.com/${brand.repo}`;

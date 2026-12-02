/*
 * The assistant's name comes from brand.json next to the app name, so a rename
 * stays one commit (decision D61).
 */
import brand from '../../../../../../brand.json';

export const FLOW: string = brand.assistantName;
export const APP: string = brand.name;

import { describe, expect, it } from 'vitest';
import { forSpeech } from './voices';

// The same cases as `markdown_and_code_are_not_read_aloud` in crates/flowship-core/src/spoken.rs.
describe('forSpeech', () => {
  it.each([
    ['**Done.** I renamed `fetchProfile` in _two_ files.', 'Done. I renamed fetchProfile in two files.'],
    ['Here it is:\n```rust\nfn main() {}\n```\nAll set.', 'Here it is: All set.'],
    ['# Plan\n> one\n> two', 'Plan. one two'],
    ['Steps:\n- Open it\n- Save it!\n1. Go', 'Steps: Open it. Save it! 1. Go.'],
    ['Use snake_case, 2 * 3 and C# in [the docs](https://a.com/x).', 'Use snake_case, 2 * 3 and C# in the docs.'],
    ['| Name | Size |\n|---|---|\n| Safari | 5 MB |', 'Name, Size. Safari, 5 MB.'],
    ['  lots \n\n of   space ', 'lots of space'],
    ['See https://www.example.com/a?b=c and *this*.', 'See example.com and this.'],
  ])('%j', (written, shown) => {
    expect(forSpeech(written)).toBe(shown);
  });
});

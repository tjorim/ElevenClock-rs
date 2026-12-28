// Documentation navigation: groups of [Markdown source, label], users first.
// scripts/site-links.test.mjs fails when a published page is missing here, so new pages
// cannot be forgotten. The developer documentation is one link to GitHub, below the groups.
export const navigation = [
  ['Using the app', [
    ['docs/user-guide.md', 'User guide'],
    ['crates/clock-core/FORMAT.md', 'Format strings'],
    ['docs/calendar-themes.md', 'Calendar themes'],
    ['docs/migration.md', 'Moving from ElevenClock'],
    ['docs/privacy.md', 'Privacy and policies'],
    ['docs/whats-new.md', 'What’s new'],
  ]],
  ['For administrators', [
    ['docs/choosing-a-package.md', 'Choosing a package'],
    ['docs/installer-deployment.md', 'Installer deployment'],
    ['docs/managed-deployment.md', 'Managed deployment'],
    ['docs/inventory.md', 'Inventory and reports'],
    ['docs/tested-configurations.md', 'Tested configurations'],
  ]],
];

export const developerIndex = 'docs/developers.md';
// Published, but not in the menu: the overview has its own link, the footer links to About.
export const titles = { 'docs/README.md': 'Documentation', 'README.md': 'About' };

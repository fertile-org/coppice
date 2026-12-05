import test from 'node:test';
import assert from 'node:assert/strict';
import { buildApplicationMenuTemplate, DOCS_URL, MENU_PATHS } from '../src/menu.mjs';

test('Help menu lists Documentation, Keyboard shortcuts, and About Coppice', () => {
  const navigated = [];
  let docsOpened = false;
  const template = buildApplicationMenuTemplate({
    isMac: false,
    openDocs: () => {
      docsOpened = true;
    },
    navigate: (path) => navigated.push(path),
  });

  const labels = template.map((item) => item.label);
  assert.deepEqual(labels, ['File', 'Edit', 'View', 'Window', 'Help']);

  const help = template.find((item) => item.label === 'Help');
  const helpLabels = help.submenu.map((item) => item.label ?? item.type);
  assert.deepEqual(helpLabels, [
    'Documentation',
    'Keyboard shortcuts',
    'separator',
    'About Coppice',
  ]);

  help.submenu[0].click();
  assert.equal(docsOpened, true);
  assert.equal(DOCS_URL, 'https://getcoppice.app/docs');

  help.submenu[1].click();
  help.submenu[3].click();
  assert.deepEqual(navigated, [MENU_PATHS.shortcuts, MENU_PATHS.about]);
});

test('macOS app menu includes About Coppice without role about', () => {
  const navigated = [];
  const template = buildApplicationMenuTemplate({
    isMac: true,
    openDocs: () => {},
    navigate: (path) => navigated.push(path),
  });

  assert.equal(template[0].label, 'Coppice');
  const about = template[0].submenu[0];
  assert.equal(about.label, 'About Coppice');
  assert.equal(about.role, undefined);
  about.click();
  assert.deepEqual(navigated, [MENU_PATHS.about]);

  const edit = template.find((item) => item.label === 'Edit');
  assert.ok(edit.submenu.some((item) => item.role === 'copy'));
  assert.ok(edit.submenu.some((item) => item.role === 'paste'));

  const view = template.find((item) => item.label === 'View');
  assert.ok(view.submenu.some((item) => item.role === 'reload'));
});

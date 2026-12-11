import test from 'node:test';
import assert from 'node:assert/strict';
import { cardDescription, lang } from '../src/lang.ts';

test('Russian regional tags resolve to the Russian management and memory labels', () => {
  for (const tag of ['ru', 'ru-RU', 'ru_RU']) {
    assert.equal(lang(tag).globalMemorySettings, 'Общие настройки памяти');
    assert.equal(lang(tag).characterCards, 'Карточки персонажей');
  }
  assert.equal(lang('zh-CN').globalMemorySettings, '全局记忆设置');
  assert.equal(lang('unsupported').globalMemorySettings, lang('en').globalMemorySettings);
});

test('Russian character labels preserve the complete English placeholder sets', () => {
  const values = text => [...text.matchAll(/\{\d+\}/g)].map(m => m[0]).sort();
  const en = lang('en'), ru = lang('ru');
  assert.deepEqual(Object.keys(ru).sort(), Object.keys(en).sort());
  for (const key of Object.keys(en)) assert.deepEqual(values(ru[key]), values(en[key]), key);
});

test('only the unchanged shipped caption is translated; no user text is rewritten', () => {
  assert.equal(cardDescription('Operit', '系统默认的角色卡配置', 'ru'), 'Стандартная карточка персонажа Operit');
  assert.equal(cardDescription('Operit', '我的描述', 'ru'), '我的描述');
  assert.equal(cardDescription('自定义', '系统默认的角色卡配置', 'ru'), '系统默认的角色卡配置');
});

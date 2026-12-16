"""Bake the film cat's 24 fps cues into task animations and interruptible gestures."""

import argparse
from pathlib import Path

from PIL import Image


HERE = Path(__file__).resolve().parent
OUTPUT = HERE.parents[1] / 'packages/external/task_status_pet/resources'
LAYOUT = (
    ('ready', 'lift', 'tap', 'enter', 'pause', 'wait'),
    ('sit', 'tail1', 'tail2', 'tail3', 'tail4', 'wave'),
    ('right', 'read', 'down', 'half', 'shut', 'smile'),
    ('fold1', 'fold2', 'fold3', 'fold4', 'fold5', 'loaf'),
    ('sigh', 'doze', 'nap', 'ear1', 'ear2', 'badges'),
)
MARKS = ('approval', 'error', 'check', 'shine')
EXITS = {
    'idle': ('wake', 63, 348),
    'approval': ('lower', 8, 183),
    'error': ('retry', 8, 135),
    'completed': ('settle', 12, 58),
}


def load_poses():
    """Read the original 64 by 48 cells without trimming them to their silhouettes."""
    with Image.open(HERE / 'poses.png') as atlas:
        return {name: atlas.crop((column * 64, row * 48, (column + 1) * 64, (row + 1) * 48))
                for row, names in enumerate(LAYOUT) for column, name in enumerate(names)}


POSES = load_poses()


def laptop():
    """Separate the computer from the original typing pose, including the covered key."""
    computer = Image.new('RGBA', (72, 48))
    cat = {color for count, color in POSES['sit'].getcolors()}
    for row in range(25, 45):
        for column in range(38, 63):
            pixel = POSES['ready'].getpixel((column, row))
            if pixel not in cat:
                computer.putpixel((column + 5, row), pixel)
    computer.putpixel((47, 40), computer.getpixel((50, 40)))
    return computer


COMPUTER = laptop()


def badge(grid, mark, progress):
    """Lift the alert from the screen or reveal the two strokes of the check mark."""
    left = MARKS.index(mark) * 16
    icon = POSES['badges'].crop((left, 0, left + 15, 15))
    if mark == 'check':
        width = (0, 3, 6, 10, 15)[progress]
        grid.alpha_composite(icon.crop((0, 0, width, 15)), (70, 15))
    else:
        size = (0, 5, 9, 13, 15)[progress]
        grid.alpha_composite(icon.resize((size, size), Image.Resampling.NEAREST),
                             (77 - size // 2, (0, 38, 28, 19, 15)[progress]))


def blink(start):
    """Close and reopen the film eyelids over a quarter second."""
    return ((start, 'half'), (start + 2, 'shut'), (start + 4, 'half'), (start + 6, ''))


def swish(start, hold):
    """Curl the tail in, let it hang, then relax it back to the seated outline."""
    end = start + 7 + hold
    return ((start, 'tail1'), (start + 2, 'tail2'), (start + 4, 'tail3'), (start + 7, 'tail4'),
            (end, 'tail3'), (end + 3, 'tail2'), (end + 6, 'tail1'), (end + 9, ''))


def render(body, gaze='', tail='', ear='', paw=0, mark='', progress=4):
    """Align the laptop, feet and eyes on one stage, changing only the active parts."""
    stage = Image.new('RGBA', (72, 48))
    typing = body in LAYOUT[0]
    stage.paste(POSES[body], (5 if typing else 0, 0))
    if tail:
        stage.paste(POSES[tail].crop((8, 28, 18, 45)), (8, 28))
    if gaze == 'up':
        stage.paste(POSES['sit'].crop((36, 12, 53, 15)), (36, 18))
        stage.paste(POSES['sit'].crop((36, 18, 53, 21)), (36, 16))
    elif gaze:
        stage.paste(POSES[gaze].crop((35, 16, 54, 22)), (35, 16))
    if paw:
        left, top = ((43, 33), (44, 30), (46, 27), (47, 24))[paw - 1]
        stage.alpha_composite(POSES['wave'].crop((47, 24, 59, 33)), (left, top))
    if ear:
        stage.paste(POSES[ear].crop((34, 11, 42, 20)), (34, 11))
    if not typing:
        stage.alpha_composite(COMPUTER)
    grid = Image.new('RGBA', (90, 88))
    grid.paste(stage.resize((90, 60), Image.Resampling.NEAREST), (0, 14))
    if isinstance(mark, int):
        for index in range(3):
            left = 71 + 5 * index
            color = '#96def7' if index == mark else '#417fbc'
            grid.paste(color, (left, 25, left + 3, 28))
    elif mark:
        badge(grid, mark, progress)
    return grid.resize((720, 704), Image.Resampling.NEAREST)


def clip(ticks, **tracks):
    """Merge independent pose cues at film timestamps, keeping holds as durations."""
    changes = {}
    for part, beats in tracks.items():
        for tick, value in beats:
            changes.setdefault(tick, {})[part] = value
    times = sorted(changes)
    assert times[0] == 0 and times[-1] < ticks
    state = {}
    for start, stop in zip(times, times[1:] + [ticks]):
        state.update(changes[start])
        yield render(**state), round(stop * 1000 / 24) - round(start * 1000 / 24)


def animations():
    """Perform the film typing and Enter shots, then give each task its own phrasing."""
    yield 'working', clip(288,
        body=((0, 'ready'), (2, 'lift'), (4, 'tap'), (7, 'ready'), (9, 'enter'), (12, 'ready'),
              (15, 'lift'), (17, 'tap'), (20, 'ready'), (23, 'enter'), (26, 'ready'),
              (36, 'pause'), (40, 'wait'), (44, 'pause'), (47, 'ready'), (49, 'enter'),
              (51, 'lift'), (53, 'tap'), (56, 'ready'), (59, 'lift'), (61, 'tap'), (64, 'ready'),
              (102, 'lift'), (107, 'tap'), (110, 'ready'), (118, 'enter'), (121, 'ready'),
              (143, 'lift'), (145, 'tap'), (148, 'enter'), (151, 'ready'), (156, 'lift'),
              (159, 'tap'), (161, 'ready'), (164, 'enter'), (166, 'lift'), (168, 'tap'),
              (171, 'ready'), (177, 'enter'), (180, 'ready'), (183, 'lift'), (185, 'tap'),
              (188, 'ready'), (216, 'lift'), (221, 'tap'), (224, 'ready'), (229, 'enter'),
              (232, 'ready'), (235, 'lift'), (237, 'tap'), (241, 'ready'), (253, 'enter'), (258, 'ready')),
        gaze=((69, 'right'), (77, 'read'), *blink(85), (97, 'down'), (113, ''),
              (124, 'right'), (140, ''), (192, 'down'), (201, 'read'), *blink(207),
              (245, 'right'), (263, 'read'), (274, 'right'), (281, '')),
        tail=(*swish(79, 14), *swish(151, 6), *swish(232, 22)))
    yield 'thinking', clip(192,
        body=((0, 'ready'), (5, 'lift'), (11, 'sit'), (178, 'lift'), (185, 'ready')),
        gaze=((3, 'read'), (9, 'right'), (19, 'up'), (51, 'right'), *blink(60),
              (76, 'down'), (106, 'read'), (123, 'right'), (140, 'up'), (168, ''), (181, 'down'), (188, '')),
        tail=(*swish(6, 27), *swish(102, 9)),
        mark=((5, 0), (12, 1), (19, 2), (29, -1), (47, 0), (56, 1), (65, 2), (75, -1),
              (98, 0), (107, 1), (116, 2), (124, -1), (148, 0), (157, 1), (166, 2), (176, '')))
    yield 'approval', clip(192,
        body=((0, 'ready'), (3, 'lift'), (5, 'sit'), (187, 'lift'), (190, 'ready')),
        paw=((5, 1), (7, 2), (9, 3), (11, 4), (17, 3), (21, 4), (36, 3),
             (104, 4), (110, 3), (115, 4), (131, 3), (183, 2), (185, 1), (187, 0)),
        gaze=((2, 'read'), (6, 'right'), (22, ''), *blink(72), (108, 'right'), (129, ''), *blink(166)),
        tail=(*swish(12, 23), *swish(118, 11)),
        mark=((3, 'approval'), (10, 'shine'), (30, 'approval'), (110, 'shine'), (129, 'approval'), (189, '')),
        progress=((3, 1), (5, 2), (7, 3), (9, 4), (183, 3), (185, 2), (187, 1)))
    yield 'completed', clip(72,
        body=((0, 'ready'), (2, 'lift'), (4, 'tap'), (7, 'ready'), (10, 'lift'), (13, 'sit'),
              (64, 'lift'), (68, 'ready')),
        gaze=((2, 'down'), (7, 'read'), (11, 'right'), (16, 'half'), (18, 'smile'), (56, 'half'), (60, '')),
        paw=((13, 1), (16, 2), (18, 3), (21, 4), (25, 3), (28, 2), (31, 1), (34, 0)),
        tail=swish(9, 24), mark=((10, 'check'), (62, '')),
        progress=((10, 1), (12, 2), (14, 3), (16, 4), (56, 3), (58, 2), (60, 1)))
    yield 'idle', clip(384,
        body=((0, 'ready'), (6, 'lift'), (11, 'sit'), (57, 'fold1'), (60, 'fold2'), (62, 'fold3'), (65, 'fold4'),
              (68, 'fold5'), (72, 'loaf'), (91, 'sigh'), (97, 'doze'), (101, 'nap'),
              (137, 'doze'), (158, 'nap'), (198, 'doze'), (219, 'nap'), (262, 'doze'),
              (286, 'nap'), (312, 'doze'), (317, 'sigh'), (321, 'loaf'), (342, 'fold5'),
              (344, 'fold4'), (346, 'fold3'), (348, 'fold2'), (351, 'fold1'), (354, 'sit'),
              (373, 'lift'), (378, 'ready')),
        gaze=((12, 'right'), (23, ''), (32, 'half'), (35, 'shut'), (41, 'half'), (44, ''), *blink(362)),
        tail=swish(6, 9), ear=((76, 'ear1'), (78, 'ear2'), (81, 'ear1'), (84, '')))
    yield 'error', clip(144,
        body=((0, 'ready'), (2, 'enter'), (4, 'ready'), (6, 'lift'), (10, 'sit'),
              (44, 'lift'), (52, 'ready'), (61, 'lift'), (65, 'sit'), (137, 'lift'), (141, 'ready')),
        gaze=((2, 'read'), (5, 'right'), (10, 'up'), *blink(23), *blink(32), (42, 'read'),
              (63, 'down'), (79, 'right'), (85, 'up'), (110, 'right'), (123, ''), (135, 'down'), (141, '')),
        tail=(*swish(4, 34), *swish(84, 5)), mark=((4, 'error'), (141, '')),
        progress=((4, 1), (6, 2), (8, 3), (10, 4), (135, 3), (137, 2), (139, 1)))
    yield 'wake', clip(11,
        body=((0, 'doze'), (1, 'sigh'), (2, 'loaf'), (3, 'fold5'), (4, 'fold4'), (5, 'fold3'),
              (6, 'fold2'), (7, 'fold1'), (8, 'sit'), (9, 'lift'), (10, 'ready')))
    yield 'lower', clip(7,
        body=((0, 'sit'), (4, 'lift'), (6, 'ready')), paw=((0, 3), (2, 2), (3, 1), (4, 0)),
        mark=((0, 'approval'), (5, '')), progress=((1, 3), (2, 2), (4, 1)))
    yield 'retry', clip(7,
        body=((0, 'sit'), (3, 'lift'), (5, 'ready')), gaze=((0, 'right'), (2, 'read'), (6, '')),
        mark=((0, 'error'), (5, '')), progress=((1, 3), (2, 2), (4, 1)))
    yield 'settle', clip(6,
        body=((0, 'sit'), (3, 'lift'), (5, 'ready')), gaze=((0, 'smile'), (2, 'half'), (4, '')),
        mark=((0, 'check'), (4, '')), progress=((1, 3), (2, 2), (3, 1)))


def transition_table(lengths):
    """Keep the runtime's interrupt windows and exit times on the same film clock."""
    lines = ['export const EXITS = {']
    for mood, (name, start, end) in EXITS.items():
        lines.append(f'  {mood}: {{ clip: "{name}", period: {lengths[mood]}, start: {round(start * 1000 / 24)}, '
                     f'end: {round(end * 1000 / 24)}, duration: {lengths[name]} }},')
    return '\n'.join([*lines, '} as const;', ''])


def bake(check):
    """Export single WebPs or verify each decoded pose and timestamp against the score."""
    lengths = {}
    neutral = render('ready')
    fixed = [(75 * 8, 45 * 8, 85 * 8, 65 * 8), (56 * 8, 67 * 8, 80 * 8, 70 * 8)]
    transitions = {name for name, start, end in EXITS.values()}
    for mood, sequence in animations():
        frames, durations = zip(*sequence)
        path = OUTPUT / f'{mood}.webp'
        lengths[mood] = sum(durations)
        loop = int(mood == 'completed' or mood in transitions)
        assert mood in transitions or frames[0] == neutral, mood
        assert frames[-1] == neutral, mood
        if not check:
            frames[0].save(path, save_all=True, append_images=frames[1:], duration=durations,
                           loop=loop, lossless=True, method=6, background=(0, 0, 0, 0))
        with Image.open(path) as animation:
            assert animation.info['loop'] == loop and animation.n_frames == len(frames), mood
            for index, (frame, duration) in enumerate(zip(frames, durations)):
                animation.seek(index)
                assert animation.convert('RGBA').tobytes() == frame.tobytes(), (mood, index)
                assert animation.info['duration'] == duration, (mood, index)
                assert all(frame.crop(box) == neutral.crop(box) for box in fixed), (mood, index)
        print(f'{mood}: {len(frames)} frames, {lengths[mood]} ms')
    table = OUTPUT.parent / 'src/transitions.ts'
    if not check:
        table.write_text(transition_table(lengths), encoding='utf-8')
    assert table.read_text(encoding='utf-8') == transition_table(lengths)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    bake(parser.parse_args().check)

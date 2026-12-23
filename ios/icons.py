import plistlib
from pathlib import Path
import re

ACCENTS = ("mauve", "blue", "teal", "green", "amber", "peach", "red")
PACKAGED_STOPS = ('stop-color="#d3b8f9"', 'stop-color="#c09af7"')
ROUNDED_GROUND = '<rect width="128" height="128" rx="28" fill="#16181d"/>'
FULL_BLEED_GROUND = '<rect width="128" height="128" fill="#16181d"/>'
BAKED_RING = '<rect x="2" y="2" width="124" height="124" rx="26" fill="none" stroke="#1e2128" stroke-width="4"/>'
ICON_SIDES = (("", 1024), ("@2x", 120), ("@3x", 180))
PRIMARY_ICON = "Icon"
ICON_RESOURCE = re.compile(r"^\s*-\s*Generated/icons/(\S+\.png)\s*$", re.MULTILINE)


class Unreadable(Exception):
    pass


def found(pattern, text, what):
    matched = re.search(pattern, text)
    if matched is None:
        raise Unreadable(f"{what} is not where build-native.py reads it: /{pattern}/")
    return matched.group(1)


def resonate_flavour(repository):
    theme = (repository / "crates/resonate-ui/src/theme.rs").read_text()
    start = theme.find("static RESONATE")
    if start < 0:
        raise Unreadable("the Resonate flavour is not in theme.rs")
    flavour = theme[start:]
    return flavour[: flavour.index("});")]


def native_accent(repository):
    return found(r"native: Accent::([A-Z][a-z]+)", resonate_flavour(repository), "the accent Resonate is built around").lower()


def resonate_accents(repository):
    flavour = resonate_flavour(repository)
    return {name: int(found(rf"{name}: 0x([0-9a-f]{{6}})", flavour, f"the {name} accent"), 16) for name in ACCENTS}


def lifted_toward_white(repository):
    launcher = (repository / "crates/resonate-ui/src/launcher.rs").read_text()
    return float(found(r"LIFTED_TOWARD_WHITE: f32 = ([0-9.]+);", launcher, "LIFTED_TOWARD_WHITE"))


def lifted(colour, toward_white):
    channels = [(colour >> shift) & 0xFF for shift in (16, 8, 0)]
    raised = [round((255 - value) * toward_white + value) for value in channels]
    return (raised[0] << 16) | (raised[1] << 8) | raised[2]


def replaced_once(drawing, old, new):
    held = drawing.count(old)
    if held != 1:
        raise Unreadable(f"packaging/resonate.svg holds {old} {held} times, not once")
    return drawing.replace(old, new)


def full_bleed(packaged):
    grounded = replaced_once(packaged, ROUNDED_GROUND, FULL_BLEED_GROUND)
    return replaced_once(grounded, BAKED_RING, "")


def recoloured(drawing, stops, colours):
    for stop, colour in zip(stops, colours):
        held = drawing.count(stop)
        if held != 1:
            raise Unreadable(f"packaging/resonate.svg holds {stop} {held} times, not once")
        drawing = drawing.replace(stop, f'stop-color="#{colour:06x}"')
    return drawing


def drawn(packaged, colour, toward_white):
    return recoloured(full_bleed(packaged), PACKAGED_STOPS, (lifted(colour, toward_white), colour))


def icon_names(accents):
    return {f"Icon{name.capitalize()}{suffix}.png" for name in accents for suffix, _ in ICON_SIDES}


def declared_in_xtool(repository):
    text = (repository / "ios/xtool.yml").read_text()
    return set(ICON_RESOURCE.findall(text))


def declared_in_info(repository):
    with (repository / "ios/Resonate/Info.plist").open("rb") as plist:
        icons = plistlib.load(plist)["CFBundleIcons"]
    primary = set(icons["CFBundlePrimaryIcon"]["CFBundleIconFiles"])
    alternates = {name: set(entry["CFBundleIconFiles"]) for name, entry in icons["CFBundleAlternateIcons"].items()}
    return primary, alternates


def check_declared(repository, generated):
    problems = []
    names = icon_names(ACCENTS)
    if generated != names:
        problems.append(f"drawn {sorted(generated)}, expected {sorted(names)}")
    in_xtool = declared_in_xtool(repository)
    if in_xtool != names:
        problems.append(f"xtool.yml lists {sorted(in_xtool ^ names)} differently from the icons drawn")
    primary, alternates = declared_in_info(repository)
    if primary != {PRIMARY_ICON}:
        problems.append(f"Info.plist's primary icon is {sorted(primary)}, not {PRIMARY_ICON}")
    wanted = {name.capitalize(): {f"Icon{name.capitalize()}"} for name in ACCENTS}
    if alternates != wanted:
        problems.append(f"Info.plist's alternate icons are {alternates}, not {wanted}")
    if problems:
        raise Unreadable("; ".join(problems))

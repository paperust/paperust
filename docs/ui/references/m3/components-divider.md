# Divider

- Source: https://m3.material.io/components/divider
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/843ffaa9-e73e-45a7-bff7-f198cac0a7c8.json
- Page updated (per site data): 2026-12-03T16:26:22.241Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Make dividers visible but not bold
- Only use dividers if items can’t be grouped with open space
- Use dividers to group things, not separate individual items

> [image: A mobile app with a list of 5 podcasts, each separated by a divider.]
> Dividers organize content in a list for easy scanning

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/748fae37c92f9134 - token table not captured]

#### Differences from M2

- Color: New color mappings and compatibility with dynamic color
- Configurations: Ability to have vertical dividers

> [image: Inbox with 3 emails, separated by GM3 dividers.]
> Dividers have new color mappings

## Specs

> [image: Diagram of divider set on horizontal line.]
> 1. Divider

#### Tokens & specs

Browse the component elements, attributes, tokens, and their values.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/77f7657eb270e53d - token table not captured]

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview/825906c9-6eed-47d1-8812-450910c1356e)

> [image: 2 dividers, in light and dark themes.]
> Divider color role in light and dark themes:
> 
> 1. Outline variant

#### Measurements

> [image: Measurement diagram of a divider with 1dp thickness and flexible width.]
> A divider can be any width

| Attribute | Value |
|---|---|
| Divider full width | 100% |
| Divider inset leading margin | 16dp |
| Divider inset trailing margin | 0dp |
| Divider middle-inset leading margin | 16dp |
| Divider middle-inset trailing margin | 16dp |
| Space between divider & supporting text | 4dp |
| Divider top margin | 8dp |
| Divider bottom margin | 8dp |

## Guidelines

> [image: Inbox app using full-width dividers to separate messages.]
> Full-width dividers

#### Usage

Dividers are one way to visually group components and create hierarchy. They can also be used to imply nested parent and child relationships.

The divider can be used in two ways: 

1. Full width
2. Inset

> [image: Inbox app using full-width dividers to separate messages.]
> Full-width dividers

> [image: Music app using inset dividers to separate songs in a playlist.]
> Inset dividers

#### Anatomy

A divider is a simple line.

> [image: Illustration of a divider.]
> 1. Divider

#### Full-width dividers

Use full-width dividers to separate larger sections of unrelated content. They can be used directly on a surface or inside other components like cards or lists.

Full-width dividers can also separate interactive areas from non-interactive areas. 

They are used to group visual elements together, and indicate when elements are related to each other from an interaction perspective.

> [image: Inbox messages visually separated by full-width dividers for improved readability.]
> Use full-width dividers to visually separate unrelated content

> [image: Non-interactive information on a card and a clickable read more link separated by a full-width divider.]
> **Do:** Use full-width divider lines to separate interactive and non-interactive areas of a container such as a card

> [image: Full-width dividers used after every piece of content on a page.]
> **Caution:** Use full-width dividers sparingly. Too many divider lines will make an interface look cluttered.

#### Inset dividers

Use inset dividers to separate related content within a section.

Inset dividers are equally indented from both sides of the screen by default.

> [image: 2 different content sections separated by an inset divider.]
> Inset dividers separate related content, such as emails in a list. They should be used with anchoring elements such as icons or avatars, and align with the leading edge of the screen.

> [image: 3 types of related content separated by inset dividers on a mobile screen.]
> Inset dividers in a list of related items

> [image: Inset divider separating body text and selection chips.]
> Inset dividers can be placed in the middle of a layout to separate elements such as body text from selection chips

##### Using dividers both ways on the same screen

If dividers are used both ways in a UI, they must reinforce the hierarchy of information within different sections.

1. To separate a different kind of content, use a full-width divider
2. To separate nested content items, use inset dividers

> [image: Dividers used to show content hierarchy: full-width for sections, inset for related items.]
> **Do:** Use a combination of inset and full-width dividers to reflect the hierarchy of information

List items with repetitive formats may not require an inset divider. Using only the margin between items is acceptable.

> [image: List with repetitive item formats. Visual separation achieved through margins only.]
> **Do:** Content may not require a divider line

#### Vertical divider

A vertical divider can be used to arrange content on a larger screen, such as separating paragraph text from video or imagery media.

> [image: Image and text side-by-side, separated by a vertical divider on a large screen.]
> Vertical divider in a large screen context

## Accessibility

Dividers are decorative elements, which have no contrast minimums.

> [image: Divider separating messages in an inbox that are already separated with type styles and spacing is annotated as decorative.]
> Decorative elements have no contrast minimums

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.77f7657eb270e53d.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Divider (`md.comp.divider`)

| Token | Value | References |
|---|---|---|
| `md.comp.divider.thickness` | 1dp |  |


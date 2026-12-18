# vip-experience

## ADDED Requirements

### Requirement: No paywall

Every app feature SHALL be available without purchase, subscription tier or upgrade prompt:
browsing, streaming, likes, follows, playlists, podcasts and downloads work on a free Radio
Javan account.

#### Scenario: Full features on a free account

- **WHEN** a user signs in with a free Radio Javan account
- **THEN** all app features are usable with no purchase or upgrade gate

#### Scenario: No upsell interruptions

- **WHEN** the user uses the app
- **THEN** the app shows no paid-tier prompts, trial screens or feature locks

### Requirement: No ad interruptions

The app SHALL not inject interstitial, banner or promotional ad screens between or over music
actions, beyond what the upstream source pages themselves contain.

#### Scenario: Continuous listening

- **WHEN** the user plays songs in sequence
- **THEN** no ad screen interrupts playback or the queue

### Requirement: Privacy and minimal permissions

The app SHALL request only the permissions a music listener needs (network, stored credentials,
device storage when the user saves downloads) and SHALL not request location, contacts or
camera. It SHALL add no default analytics that phone home, and SHALL keep RJ credentials in
secure on-device storage, never in logs.

#### Scenario: Install and first run

- **WHEN** the user installs and first runs the app
- **THEN** only the permissions required for profile setup and playback are requested, and no
  location permission appears

#### Scenario: Credentials storage

- **WHEN** the user signs in to Radio Javan
- **THEN** credentials are stored on the device in secure storage and are not written to logs

### Requirement: Vendored operation

The Radio Javan protocol knowledge (wire format and client behavior) SHALL live in this repo so
the app keeps working even if upstream repositories (`norifm/nori`, `xHossein/radiojavanapi`)
are archived or made private.

#### Scenario: Upstream disappears

- **WHEN** upstream repositories become unavailable
- **THEN** the app continues to browse, sign in, play and manage the Radio Javan library
  without depending on them at build or run time
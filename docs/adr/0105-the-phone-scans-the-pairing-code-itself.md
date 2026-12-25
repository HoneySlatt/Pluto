# 0105. The phone scans the pairing code itself

- Status: Accepted
- Date: 2026-12-25

## Context

A phone joins a server today by an address and a token typed by hand. T3 Code pairs with a QR code:
the server makes a pairing address that holds a one-time token, a screen shows it as a QR code, and
T3's phone app scans it with its own camera view.

The owner asked for the QR code, on the desktop and in the Android app, and approved the crate that
draws one (`qrcode`, MIT or Apache-2.0).

## Decision

The desktop client shows the pairing address as a QR code. Pluto's Android app reads it with a
scanner of its own, opened by a "Scan" button: the token goes from the screen to the app and
through nothing else.

The app asks for the camera only when the scanner opens, and works without it: the address and the
token can still be typed. The scanner uses CameraX for the picture and ZXing's core to read the
code, both Apache-2.0.

## Alternatives considered

- **The phone's own camera app, which opens a `pluto://` link.** No permission and no library, but
  the token passes through the camera app, and any other app may declare itself for that link.
  Rejected by the owner.
- **Both.** Rejected by the owner: the cost of the first and the fault of the second.
- **Google's code scanner.** It needs Google's services on the phone and sends nothing to Pluto's
  own code to check. Not weighed further.

## Consequences

- The Android app gains the camera permission and two libraries, the first addition to it since it
  was kept to fixes ([ADR-0094](0094-the-android-app-moves-to-uwui-too.md)): the owner asked for it.
- The code on screen is a secret while it is valid: it is shown only on a press, and hidden when
  its page closes or its token is used or expires.
- A picture of the code taken by another phone pairs that phone. The token's short life and single
  use, which are the server's, are the bound.

## Validation and reconsideration

On the fixture, a code shown by the desktop client is read by the app on an emulator or by a test
of the decoder, and the phone is paired; a code used once pairs nothing more. On the owner's phone
it is tried by the owner. Reconsider if Android gains a scanner that needs neither a permission nor
Google's services.

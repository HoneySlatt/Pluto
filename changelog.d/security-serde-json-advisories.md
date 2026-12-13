- The desktop client and the phone read the server's JSON with serde_json 1.0.157, which fixes
  three advisories, among them a stack overflow on deeply nested input (ADR-0053).

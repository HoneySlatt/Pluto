//! Which of the files that a pull request changes are for tests, by the names that they usually have
//! (`changedFileKind.ts`).

const GENERATED_FILES: [&str; 26] = [
    ".terraform.lock.hcl",
    "bun.lock",
    "bun.lockb",
    "cargo.lock",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "gemfile.lock",
    "go.sum",
    "go.work.sum",
    "gradle.lockfile",
    "mix.lock",
    "module.bazel.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "package.resolved",
    "packages.lock.json",
    "pdm.lock",
    "pipfile.lock",
    "pixi.lock",
    "pnpm-lock.yaml",
    "podfile.lock",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];
const GENERATED_ENDS: [&str; 33] = [
    ".g.dart",
    ".freezed.dart",
    ".designer.cs",
    ".g.cs",
    ".g.i.cs",
    ".pb.go",
    ".pb.gw.go",
    ".pb.swift",
    ".grpc.swift",
    ".pb.dart",
    ".pbgrpc.dart",
    ".pbenum.dart",
    ".pbjson.dart",
    ".pbserver.dart",
    "_pb2.py",
    "_pb2.pyi",
    "_pb2_grpc.py",
    "_pb2_grpc.pyi",
    "_pb.js",
    "_pb.ts",
    "_pb.d.ts",
    ".pb.cc",
    ".pb.h",
    ".min.js",
    ".min.css",
    ".js.map",
    ".cjs.map",
    ".mjs.map",
    ".jsx.map",
    ".d.ts.map",
    ".d.cts.map",
    ".d.mts.map",
    ".css.map",
];
const GENERATED_FOLDERS: [&str; 3] = ["__generated__", "_generated", "generated"];

/// What a mock is called, before its extension or at the start of its name.
const MOCKS: [&str; 4] = ["mock", "fixture", "stub", "fake"];
const MOCK_FOLDERS: [&str; 10] = [
    "__fixtures__",
    "__mocks__",
    "__snapshots__",
    "fakes",
    "fixture",
    "fixtures",
    "mock",
    "mocks",
    "stubs",
    "testdata",
];

/// What the name of a test ends with, before its extension.
const TEST_STEMS: [&str; 10] = [
    ".test", ".spec", ".e2e", ".eval", ".stories", "_test", "_tests", "_spec", ".test-d", ".spec-d",
];
const CLASSES: [&str; 9] = [
    "java", "kt", "kts", "scala", "groovy", "cs", "php", "swift", "m",
];
const TEST_FOLDERS: [&str; 9] = [
    "__tests__",
    "__test__",
    "cypress",
    "e2e",
    "evals",
    "spec",
    "specs",
    "test",
    "tests",
];

/// `isTestChangedFile`: a test, or what tests stand on.
pub(super) fn is_for_tests(path: &str) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folders = folders.to_lowercase();
    let within = |of: &[&str]| folders.split('/').any(|folder| of.contains(&folder));
    let lower = name.to_lowercase();
    if is_generated(&lower) || within(&GENERATED_FOLDERS) {
        return false;
    }
    is_mock(name, &lower) || within(&MOCK_FOLDERS) || is_test(name, &lower) || within(&TEST_FOLDERS)
}

fn is_generated(lower: &str) -> bool {
    GENERATED_FILES.contains(&lower)
        || lower.starts_with("zz_generated.")
        || lower.contains(".generated.")
        || lower.contains(".gen.")
        || GENERATED_ENDS.iter().any(|end| lower.ends_with(end))
}

/// What comes before the extension of a name, and that extension; `None` without one.
fn stem(name: &str) -> Option<(&str, &str)> {
    name.rsplit_once('.').filter(|(_, end)| !end.is_empty())
}

fn is_mock(name: &str, lower: &str) -> bool {
    let of = |kind: &str| {
        let within = stem(lower).is_some_and(|(stem, _)| {
            let last = stem.rsplit_once('.').map(|(_, last)| last);
            last.is_some_and(|last| last.strip_suffix('s').unwrap_or(last) == kind)
        });
        // Case-sensitive after the first letter: `MockClock.ts` is a mock, `Mockup.ts` is not.
        let Some(rest) = name.get(1..).and_then(|rest| rest.strip_prefix(&kind[1..])) else {
            return within;
        };
        let parts = |rest: &str| {
            let next = rest.chars().next();
            next.is_none_or(|c| matches!(c, '-' | '_' | '.' | 'A'..='Z'))
        };
        let first = name[..1].eq_ignore_ascii_case(&kind[..1]);
        within || first && (parts(rest) || rest.strip_prefix('s').is_some_and(parts))
    };
    lower.ends_with(".snap") || MOCKS.iter().any(|kind| of(kind))
}

fn is_test(name: &str, lower: &str) -> bool {
    let script = |end: &str| {
        let end = end.strip_suffix('x').unwrap_or(end);
        let end = end.strip_prefix(['c', 'm']).unwrap_or(end);
        matches!(end, "js" | "ts")
    };
    let by_stem = stem(lower).is_some_and(|(stem, end)| {
        TEST_STEMS
            .iter()
            .any(|test| stem.ends_with(test) && (!test.ends_with("-d") || script(end)))
            || stem.ends_with(".cy") && script(end)
            || matches!(stem, "vitest.setup" | "jest.setup")
    });
    // Case-sensitive: `FooTest.java` is a test class, `Latest.java` is not.
    let class = stem(name).is_some_and(|(stem, end)| {
        let named = ["Test", "Tests", "Spec"];
        CLASSES.contains(&end) && named.iter().any(|named| stem.ends_with(named))
    });
    let python = lower.strip_suffix(".py").is_some_and(|stem| {
        matches!(stem, "tests" | "conftest")
            || stem
                .strip_prefix("test_")
                .is_some_and(|rest| !rest.is_empty())
    });
    by_stem || class || python
}

#[cfg(test)]
mod tests {
    use super::is_for_tests;

    #[test]
    fn a_file_for_tests_is_known_by_its_name() {
        for path in [
            "src/a.test.ts",
            "src/a.Spec.tsx",
            "a.test-d.mts",
            "a.cy.js",
            "go/a_test.go",
            "py/test_a.py",
            "py/conftest.py",
            "jest.setup.js",
            "src/FooTest.java",
            "src/FooTests.cs",
            "Tests/a.rs",
            "web/e2e/a.ts",
            "a.snap",
            "src/a.mock.ts",
            "src/a.fixtures.json",
            "MockClock.ts",
            "mocks.rs",
            "fakes-a.rs",
            "Stub",
            "x/__mocks__/fs.js",
        ] {
            assert!(is_for_tests(path), "{path}");
        }
        for path in [
            "",
            "/",
            "é",
            "src/a.rs",
            "Latest.java",
            "Mockup.ts",
            "mockery.rs",
            "src/a.testing.ts",
            "a.test-d.rs",
            "a.cy.rs",
            "test_.py",
            "contest.py",
            "a.test.",
            "tests/__generated__/a.ts",
            "tests/cargo.lock",
            "test/a.min.js",
            "test/a.gen.ts",
            "attests/a.rs",
        ] {
            assert!(!is_for_tests(path), "{path}");
        }
    }
}

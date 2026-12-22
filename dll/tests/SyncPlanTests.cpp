#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/SyncPlan.h"

using namespace ts2mp;

namespace {
    const std::string kShaA(64, 'a');
    const std::string kShaB(64, 'b');

    struct Hasher {
        int calls = 0;
        std::string answer;
        std::function<std::optional<std::string>(const std::string&)> Fn()
        {
            return [this](const std::string&) -> std::optional<std::string> {
                ++calls;
                return answer;
            };
        }
    };
}

TEST_CASE("plan refuses duplicate paths by case")
{
    test::TempDir root;
    Manifest m{{{"N001/A", 1, kShaA}, {"n001/a", 1, kShaA}}};
    Hasher h;
    CHECK_FALSE(PlanSync(root.Path(), m, {}, {}, h.Fn()).ok);
}

TEST_CASE("plan refuses hostile path and bad sha")
{
    test::TempDir root;
    Hasher h;
    CHECK_FALSE(PlanSync(root.Path(), Manifest{{{"../evil", 1, kShaA}}}, {}, {}, h.Fn()).ok);
    CHECK_FALSE(PlanSync(root.Path(), Manifest{{{"N001/a", 1, "xyz"}}}, {}, {}, h.Fn()).ok);
}

TEST_CASE("unchanged file with fresh cache is not hashed")
{
    test::TempDir root;
    Manifest m{{{"N001/a", 10, kShaA}}};
    Hasher h;
    auto plan = PlanSync(root.Path(), m, {{"N001/a", 10, 1234, kShaA}}, {{"N001/a", 10, 1234}}, h.Fn());
    REQUIRE(plan.ok);
    CHECK(plan.toGet.empty());
    CHECK(h.calls == 0);
    CHECK(plan.keptCache.size() == 1);
}

TEST_CASE("same size without cache is hashed once")
{
    test::TempDir root;
    Manifest m{{{"N001/a", 10, kShaA}}};
    Hasher good;
    good.answer = kShaA;
    auto kept = PlanSync(root.Path(), m, {}, {{"N001/a", 10, 1}}, good.Fn());
    CHECK(kept.toGet.empty());
    CHECK(good.calls == 1);

    Hasher bad;
    bad.answer = kShaB;
    auto changed = PlanSync(root.Path(), m, {}, {{"N001/a", 10, 1}}, bad.Fn());
    REQUIRE(changed.toGet.size() == 1);
    CHECK(changed.bytesToGet == 10);
}

TEST_CASE("local files not in the manifest are deleted")
{
    test::TempDir root;
    Manifest m{{{"N001/a", 10, kShaA}, {"N001/b", 5, kShaB}}};
    Hasher h;
    auto plan = PlanSync(root.Path(), m, {}, {{"N004/N004_Neighborhood.package", 3, 1}, {"x.part", 1, 1}}, h.Fn());
    REQUIRE(plan.ok);
    CHECK(plan.toDelete == std::vector<std::string>{"N004/N004_Neighborhood.package", "x.part"});
    CHECK(plan.toGet.size() == 2);
    CHECK(plan.bytesToGet == 15);
}

TEST_CASE("cache save and load round trip")
{
    test::TempDir dir;
    std::vector<CacheEntry> entries{{u8"N001/é.package", 10, 1234, kShaA}};
    REQUIRE(SaveCache(dir.Path() / "cache.json", entries));
    auto loaded = LoadCache(dir.Path() / "cache.json");
    REQUIRE(loaded.size() == 1);
    CHECK(loaded[0].path == u8"N001/é.package");
    CHECK(loaded[0].size == 10);
    CHECK(loaded[0].mtime == 1234);
    CHECK(loaded[0].sha256 == kShaA);
    CHECK(LoadCache(dir.Path() / "missing.json").empty());
}

TEST_CASE("scan local lists files with forward slashes")
{
    test::TempDir root;
    test::WriteFile(root.Path() / "N001" / "Lots" / "a.package", "abc");
    auto files = ScanLocal(root.Path());
    REQUIRE(files.size() == 1);
    CHECK(files[0].path == "N001/Lots/a.package");
    CHECK(files[0].size == 3);
}

TEST_CASE("files the game makes in the copy are kept")
{
    test::TempDir root;
    Manifest m{{{"N001/a", 10, kShaA}}};
    Hasher h;
    auto plan = PlanSync(root.Path(), m, {}, {{"NeighborhoodManager.package", 3, 1}, {"Tutorial/Tutorial_Neighborhood.package", 3, 1},
                                             {"neighborhoodmanager.package.part", 1, 1}, {"N002/x", 1, 1}}, h.Fn());
    REQUIRE(plan.ok);
    CHECK(plan.toDelete == std::vector<std::string>{"neighborhoodmanager.package.part", "N002/x"});
}

TEST_CASE("a malformed cache file is ignored")
{
    test::TempDir root;
    auto file = root.Path() / "cache.json";
    for (const char* text : {R"({"v":"1","files":[]})", R"({"v":1,"files":[{"path":"a"}]})", R"({"v":1,"files":[{}]})", R"([1,2])"}) {
        test::WriteFile(file, text);
        CHECK(LoadCache(file).empty());
    }
}

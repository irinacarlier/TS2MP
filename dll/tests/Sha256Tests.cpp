#include "doctest/doctest.h"
#include "TestUtil.h"
#include "core/Sha256.h"

using namespace ts2mp;

TEST_CASE("sha256 known vectors")
{
    CHECK(Sha256().HexDigest() == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    Sha256 abc;
    abc.Update("abc", 3);
    CHECK(abc.HexDigest() == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

TEST_CASE("sha256 in pieces equals one piece")
{
    Sha256 pieces;
    pieces.Update("a", 1);
    pieces.Update("b", 1);
    pieces.Update("c", 1);
    CHECK(pieces.HexDigest() == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

TEST_CASE("sha256 of a file")
{
    test::TempDir dir;
    test::WriteFile(dir.Path() / "f.bin", "abc");
    CHECK(Sha256File(dir.Path() / "f.bin") == std::optional<std::string>("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    CHECK_FALSE(Sha256File(dir.Path() / "missing.bin").has_value());
}

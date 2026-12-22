cmake_minimum_required(VERSION 3.24)
project(TS2MP LANGUAGES C CXX)

if(NOT CMAKE_SIZEOF_VOID_P EQUAL 4)
    message(FATAL_ERROR "The game is 32-bit: configure with the x86 preset (-A Win32).")
endif()

include(cmake/Version.cmake)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

add_compile_options(/W4 /WX /utf-8 /permissive- /EHsc)
add_compile_definitions(_WIN32_WINNT=0x0A00 WIN32_LEAN_AND_MEAN NOMINMAX UNICODE _UNICODE
                        TS2MP_VERSION_STRING="${TS2MP_VERSION}")

configure_file(src/version.rc.in ${CMAKE_CURRENT_BINARY_DIR}/version.rc @ONLY)

add_library(monocypher STATIC third_party/monocypher/monocypher.c third_party/monocypher/monocypher-ed25519.c)
target_compile_options(monocypher PRIVATE /W3 /WX- /wd4244)

file(GLOB CORE_SOURCES CONFIGURE_DEPENDS src/core/*.cpp src/net/*.cpp)
add_library(ts2mp_core STATIC ${CORE_SOURCES})
target_include_directories(ts2mp_core PUBLIC src third_party)
target_link_libraries(ts2mp_core PUBLIC monocypher ws2_32 bcrypt version shell32 ole32)

file(GLOB GAME_SOURCES CONFIGURE_DEPENDS src/game/*.cpp)
add_library(TSAutomation SHARED ${GAME_SOURCES} src/TSAutomation.def src/resources.rc ${CMAKE_CURRENT_BINARY_DIR}/version.rc)
target_link_libraries(TSAutomation PRIVATE ts2mp_core)

file(GLOB TEST_SOURCES CONFIGURE_DEPENDS tests/*.cpp)
add_executable(ts2mp_tests ${TEST_SOURCES} ${CMAKE_CURRENT_BINARY_DIR}/version.rc)
target_link_libraries(ts2mp_tests PRIVATE ts2mp_core)
target_include_directories(ts2mp_tests PRIVATE tests)

enable_testing()
add_test(NAME ts2mp_tests COMMAND ts2mp_tests WORKING_DIRECTORY $<TARGET_FILE_DIR:ts2mp_tests>)
add_custom_command(TARGET ts2mp_tests POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E copy_directory ${CMAKE_CURRENT_SOURCE_DIR}/lang $<TARGET_FILE_DIR:ts2mp_tests>/lang)

cmake_minimum_required(VERSION 3.18)

if(NOT DEFINED VERSION_NAME)
    set(VERSION_NAME "0.1.0")
endif()

project(fcitx5-android-plugin-goviet VERSION ${VERSION_NAME})

# For reproducible build
add_link_options("LINKER:--hash-style=gnu,--build-id=none")

# prefab dependency
find_package(fcitx5 REQUIRED CONFIG)
get_target_property(FCITX5_CMAKE_MODULES fcitx5::cmake INTERFACE_INCLUDE_DIRECTORIES)
set(CMAKE_MODULE_PATH ${FCITX5_CMAKE_MODULES} ${CMAKE_MODULE_PATH})

find_package(ECM MODULE)
find_package(Fcitx5Core MODULE)
find_package(Fcitx5Module MODULE)

set(REQUIRED_FCITX_VERSION 5.1.0)

# ---------------------------------------------------------------------------
# Rust core (goviet-core)
# ---------------------------------------------------------------------------
get_filename_component(GOVIET_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../.." ABSOLUTE)
set(GOVIET_ENGINE_DIR "${GOVIET_REPO_ROOT}/engine")
set(GOVIET_HEADER_DIR "${GOVIET_ENGINE_DIR}/include")

if(NOT DEFINED ANDROID_ABI)
    set(ANDROID_ABI "arm64-v8a")
endif()

if(ANDROID_ABI STREQUAL "arm64-v8a")
    set(GOVIET_RUST_TARGET "aarch64-linux-android")
elseif(ANDROID_ABI STREQUAL "armeabi-v7a")
    set(GOVIET_RUST_TARGET "armv7-linux-androideabi")
elseif(ANDROID_ABI STREQUAL "x86")
    set(GOVIET_RUST_TARGET "i686-linux-android")
elseif(ANDROID_ABI STREQUAL "x86_64")
    set(GOVIET_RUST_TARGET "x86_64-linux-android")
else()
    message(FATAL_ERROR "goviet: unsupported Android ABI '${ANDROID_ABI}'")
endif()

find_program(GOVIET_CARGO_EXECUTABLE cargo REQUIRED)

# Prefer the NDK's target-specific clang wrapper.  The generic `clang` binary
# needs an explicit --target, which cargo would not pass on its own.
set(GOVIET_RUST_LINKER "${CMAKE_C_COMPILER}")
if(DEFINED ANDROID_TOOLCHAIN_ROOT AND DEFINED ANDROID_TOOLCHAIN_PREFIX
   AND DEFINED ANDROID_PLATFORM_LEVEL)
    set(GOVIET_NDK_CLANG
        "${ANDROID_TOOLCHAIN_ROOT}/bin/${ANDROID_TOOLCHAIN_PREFIX}${ANDROID_PLATFORM_LEVEL}-clang")
    if(EXISTS "${GOVIET_NDK_CLANG}")
        set(GOVIET_RUST_LINKER "${GOVIET_NDK_CLANG}")
    endif()
endif()

if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    set(GOVIET_CARGO_PROFILE_DIR "debug")
    set(GOVIET_CARGO_PROFILE_ARGS "")
else()
    set(GOVIET_CARGO_PROFILE_DIR "release")
    set(GOVIET_CARGO_PROFILE_ARGS "--release")
endif()

set(GOVIET_CARGO_TARGET_DIR "${GOVIET_ENGINE_DIR}/target"
    CACHE PATH "Cargo target directory for goviet-core")
set(GOVIET_CORE_ARCHIVE
    "${GOVIET_CARGO_TARGET_DIR}/${GOVIET_RUST_TARGET}/${GOVIET_CARGO_PROFILE_DIR}/libgoviet_core.a")

string(TOUPPER "${GOVIET_RUST_TARGET}" GOVIET_RUST_TARGET_UPPER)
string(REPLACE "-" "_" GOVIET_RUST_TARGET_UPPER "${GOVIET_RUST_TARGET_UPPER}")

add_custom_command(
    OUTPUT "${GOVIET_CORE_ARCHIVE}"
    COMMAND ${CMAKE_COMMAND} -E env
        "CARGO_TARGET_DIR=${GOVIET_CARGO_TARGET_DIR}"
        "CC_${GOVIET_RUST_TARGET}=${CMAKE_C_COMPILER}"
        "AR_${GOVIET_RUST_TARGET}=${CMAKE_AR}"
        "CARGO_TARGET_${GOVIET_RUST_TARGET_UPPER}_LINKER=${GOVIET_RUST_LINKER}"
        "${GOVIET_CARGO_EXECUTABLE}" build ${GOVIET_CARGO_PROFILE_ARGS} --lib
            --target "${GOVIET_RUST_TARGET}"
            --manifest-path "${GOVIET_ENGINE_DIR}/Cargo.toml"
    WORKING_DIRECTORY "${GOVIET_ENGINE_DIR}"
    DEPENDS
        "${GOVIET_ENGINE_DIR}/Cargo.toml"
        "${GOVIET_ENGINE_DIR}/Cargo.lock"
        "${GOVIET_ENGINE_DIR}/src/lib.rs"
        "${GOVIET_ENGINE_DIR}/src/composer.rs"
        "${GOVIET_ENGINE_DIR}/src/onset.rs"
        "${GOVIET_ENGINE_DIR}/src/rime.rs"
        "${GOVIET_ENGINE_DIR}/src/unicode.rs"
    COMMENT "Building goviet-core for ${GOVIET_RUST_TARGET}"
    VERBATIM)

add_custom_target(goviet_core_build DEPENDS "${GOVIET_CORE_ARCHIVE}")

add_library(goviet_core STATIC IMPORTED GLOBAL)
set_target_properties(goviet_core PROPERTIES
    IMPORTED_LOCATION "${GOVIET_CORE_ARCHIVE}")

# ---------------------------------------------------------------------------
# fcitx5 addon
# ---------------------------------------------------------------------------
add_fcitx5_addon(goviet goviet-im.cpp)
add_dependencies(goviet goviet_core_build)
target_compile_features(goviet PRIVATE cxx_std_20)
target_link_libraries(goviet PRIVATE Fcitx5::Core Fcitx5::Config goviet_core)
if(ANDROID)
    # Rust's std references libdl (and liblog through panic_abort); make the
    # native dependencies explicit for the final shared-library link.
    target_link_libraries(goviet PRIVATE dl log)
endif()
target_include_directories(goviet PRIVATE "${GOVIET_HEADER_DIR}")

configure_file(goviet-addon.conf.in
    "${CMAKE_CURRENT_BINARY_DIR}/goviet-addon.conf" @ONLY)

install(FILES "${CMAKE_CURRENT_BINARY_DIR}/goviet-addon.conf"
    RENAME goviet.conf
    DESTINATION "${FCITX_INSTALL_PKGDATADIR}/addon"
    COMPONENT config)
install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/goviet.conf.in"
    RENAME goviet.conf
    DESTINATION "${FCITX_INSTALL_PKGDATADIR}/inputmethod"
    COMPONENT config)

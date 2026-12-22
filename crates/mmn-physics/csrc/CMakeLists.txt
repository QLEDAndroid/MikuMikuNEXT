cmake_minimum_required(VERSION 3.20)
project(mmn_jolt_bridge LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if (NOT DEFINED JOLT_BUILD_DIR)
    message(FATAL_ERROR "JOLT_BUILD_DIR must be defined")
endif()
if (NOT DEFINED BULLET_SRC_DIR)
    message(FATAL_ERROR "BULLET_SRC_DIR must be defined")
endif()

if (NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release CACHE STRING "" FORCE)
endif()

# Configure Jolt Physics for deterministic, MSVC-compatible static linking.
set(TARGET_UNIT_TESTS OFF CACHE BOOL "" FORCE)
set(TARGET_HELLO_WORLD OFF CACHE BOOL "" FORCE)
set(TARGET_PERFORMANCE_TEST OFF CACHE BOOL "" FORCE)
set(TARGET_SAMPLES OFF CACHE BOOL "" FORCE)
set(TARGET_VIEWER OFF CACHE BOOL "" FORCE)

set(USE_SSE4_2 ON CACHE BOOL "" FORCE)
set(USE_AVX2 ON CACHE BOOL "" FORCE)
set(CROSS_PLATFORM_DETERMINISTIC ON CACHE BOOL "" FORCE)
set(INTERPROCEDURAL_OPTIMIZATION OFF CACHE BOOL "" FORCE)
set(USE_STATIC_MSVC_RUNTIME_LIBRARY OFF CACHE BOOL "" FORCE)
set(ENABLE_ALL_WARNINGS OFF CACHE BOOL "" FORCE)
set(FLOATING_POINT_EXCEPTIONS_ENABLED OFF CACHE BOOL "" FORCE)
set(DEBUG_RENDERER_IN_DEBUG_AND_RELEASE OFF CACHE BOOL "" FORCE)
set(PROFILER_IN_DEBUG_AND_RELEASE OFF CACHE BOOL "" FORCE)
set(ENABLE_OBJECT_STREAM OFF CACHE BOOL "" FORCE)
set(ENABLE_INSTALL OFF CACHE BOOL "" FORCE)
set(JPH_ENABLE_ASSERTS OFF CACHE BOOL "" FORCE)

set(JPH_USE_DX12 OFF CACHE BOOL "" FORCE)
set(JPH_USE_VK OFF CACHE BOOL "" FORCE)
set(JPH_USE_MTL OFF CACHE BOOL "" FORCE)
set(JPH_USE_WGPU OFF CACHE BOOL "" FORCE)
set(JPH_USE_CPU_COMPUTE OFF CACHE BOOL "" FORCE)

add_subdirectory("${JOLT_BUILD_DIR}" jolt_build EXCLUDE_FROM_ALL)

add_library(jolt_bridge STATIC
    jolt_bridge.cpp
    jolt_bridge.h
)

target_include_directories(jolt_bridge PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}")
target_compile_definitions(jolt_bridge PRIVATE NDEBUG)
target_compile_options(jolt_bridge PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/O2>
    $<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O3>
)
target_link_libraries(jolt_bridge PUBLIC Jolt)

# Upstream Bullet3 core (LinearMath, BulletCollision, BulletDynamics — zlib license).
file(GLOB_RECURSE BULLET_LINEAR_MATH_SRCS "${BULLET_SRC_DIR}/LinearMath/*.cpp")
file(GLOB_RECURSE BULLET_COLLISION_SRCS "${BULLET_SRC_DIR}/BulletCollision/*.cpp")
file(GLOB_RECURSE BULLET_DYNAMICS_SRCS "${BULLET_SRC_DIR}/BulletDynamics/*.cpp")
set(BULLET_CORE_SRCS ${BULLET_LINEAR_MATH_SRCS} ${BULLET_COLLISION_SRCS} ${BULLET_DYNAMICS_SRCS})
list(FILTER BULLET_CORE_SRCS EXCLUDE REGEX "TaskScheduler|btCollisionWorldImporter")

add_library(Bullet3Core STATIC ${BULLET_CORE_SRCS})
target_include_directories(Bullet3Core PUBLIC "${BULLET_SRC_DIR}")
target_compile_definitions(Bullet3Core PUBLIC NDEBUG)
target_compile_options(Bullet3Core PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/O2 /W0>
    $<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O3 -w>
)

add_library(bullet_bridge STATIC
    bullet_bridge.cpp
    bullet_bridge.h
)
target_include_directories(bullet_bridge PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}")
target_compile_definitions(bullet_bridge PRIVATE NDEBUG)
target_compile_options(bullet_bridge PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/O2>
    $<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-O3>
)
target_link_libraries(bullet_bridge PUBLIC Bullet3Core)

install(TARGETS jolt_bridge Jolt bullet_bridge Bullet3Core
    ARCHIVE DESTINATION lib
    LIBRARY DESTINATION lib
)

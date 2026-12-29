add_library(pamuso hitsound.c hitsample.c hitobject.c timingpoint.c file_handler.c reader.c writer.c)
target_include_directories(pamuso PUBLIC ${PROJECT_SOURCE_DIR}/include)
target_compile_features(pamuso PUBLIC c_std_23)

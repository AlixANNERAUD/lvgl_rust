#ifndef LVGL_API_H
#define LVGL_API_H

#ifdef __cplusplus
extern "C"
{
#endif

#include "../lvgl/lvgl.h"

    lv_color_t _LV_COLOR_MAKE(uint8_t r, uint8_t g, uint8_t b);
    uint16_t _LV_COLOR_GET_R(lv_color_t color);
    uint16_t _LV_COLOR_GET_G(lv_color_t color);
    uint16_t _LV_COLOR_GET_B(lv_color_t color);
    uint16_t _LV_COLOR_GET_A(lv_color_t color);

    /** Whether `obj` is being deleted (its `LV_EVENT_DELETE` was sent). */
    bool lvgl_sys_obj_is_deleting(const lv_obj_t * obj);

    /**
     * Whether LVGL is sending an event to `obj` right now (its event list is
     * being traversed): adding a handler may reallocate the list under a
     * copy of its header that LVGL frees if the object is deleted during
     * the send (lv_event.c:111, 145).
     */
    bool lvgl_sys_obj_events_traversing(const lv_obj_t * obj);

    /** The point (absolute coordinates) of an `LV_EVENT_HIT_TEST`
     *  parameter, whose type LVGL declares in a private header. */
    lv_point_t lvgl_sys_hit_test_point(const lv_hit_test_info_t * info);

    /** The current result of an `LV_EVENT_HIT_TEST` parameter: whether the
     *  point can click the object. */
    bool lvgl_sys_hit_test_result(const lv_hit_test_info_t * info);

    /** Sets the result of an `LV_EVENT_HIT_TEST` parameter. */
    void lvgl_sys_hit_test_set_result(lv_hit_test_info_t * info, bool res);

#if LV_USE_KEYBOARD
    /**
     * Makes a keyboard forget its textarea without touching it (unlike
     * `lv_keyboard_set_textarea(kb, NULL)`), for when the textarea is being
     * deleted.
     */
    void lvgl_sys_keyboard_forget_textarea(lv_obj_t * keyboard);
#endif

#if LV_USE_OBJ_ID
    /** Stores `id` in the object without calling `lv_obj_free_id` or
     *  `lv_obj_assign_id`, for applications that implement the OBJ_ID hooks. */
    void lvgl_sys_obj_set_id_raw(lv_obj_t * obj, void * id);
#endif

    /**
     * Gives every draw buffer of `disp` the shape the next refresh renders
     * into (the whole screen in full and direct modes, `lv_refr.c:908-925`),
     * after a change of resolution, rotation, color format or render mode.
     * LVGL reshapes only the active buffer, when it renders into it; in
     * direct mode with two buffers it first copies areas between them with
     * their previous shapes (`lv_refr.c:780`). Nothing to do in partial
     * mode, where each area is reshaped before rendering. Returns false if
     * a buffer is too small for the new shape (it is then left unchanged).
     */
    bool lvgl_sys_display_reshape_buffers(lv_display_t * disp);

    /**
     * The offset of the display as `lv_display_set_offset` stored it
     * (`disp->offset_x`, `disp->offset_y`). `lv_display_get_offset_x` and
     * `_y` return other values with a rotation (`lv_display.c:436-474`),
     * but `call_flush_cb` adds the stored offset to the area it passes to
     * the flush callback (`lv_refr.c:1453-1456`), so the position of that
     * area in a direct or full buffer is the area minus the stored offset.
     */
    void lvgl_sys_display_raw_offset(const lv_display_t * disp, int32_t * x, int32_t * y);

    /**
     * Whether `obj` is an object without parent that `disp` lists: one of its
     * screens or layers (`disp->screens`, filled by `lv_obj_create(NULL)`).
     * Only compares pointers: `obj` may be dangling or garbage, and either
     * argument may be NULL (false). Used to check the parameter that a raw
     * sender passes with a screen load event.
     */
    bool lvgl_sys_display_has_screen(const lv_display_t * disp, const lv_obj_t * obj);

    /** Removes the image cache entries decoded from `src` (forwards to
     *  `lv_image_cache_drop`). Kept for compatibility: LVGL 9.6.1 declares
     *  `lv_image_cache_drop` in `lv_image_decoder.h`, and new code calls it
     *  directly. */
    void lvgl_sys_image_cache_drop(const void * src);

    /**
     * The fields of a class descriptor that `lvgl_sys_obj_class_init` writes.
     * `lv_obj_class_t` is declared in a private header and has bitfields, so
     * Rust code cannot build one. A zero value inherits from the base
     * class, as in a zero-initialized descriptor, except for
     * `theme_inheritable`.
     */
    typedef struct {
        const lv_obj_class_t * base_class;
        void (*constructor_cb)(const lv_obj_class_t * class_p, lv_obj_t * obj);
        void (*destructor_cb)(const lv_obj_class_t * class_p, lv_obj_t * obj);
        void (*event_cb)(const lv_obj_class_t * class_p, lv_event_t * e);
        const char * name;
        int32_t width_def;
        int32_t height_def;
        /** Bytes of an instance, 0 for the size of the base class's. */
        uint32_t instance_size;
        /** A `lv_obj_class_editable_t` value. */
        uint8_t editable;
        /** A `lv_obj_class_group_def_t` value. */
        uint8_t group_def;
        /** A `lv_obj_class_theme_inheritable_t` value. */
        uint8_t theme_inheritable;
    } lvgl_sys_obj_class_descriptor_t;

    /**
     * Writes a class descriptor into the `capacity` bytes at `class_p`: the
     * fields of `descriptor`, and zero in every other field. Returns false and
     * writes nothing if `capacity` is smaller than `sizeof(lv_obj_class_t)`,
     * `class_p` is not aligned for it, `base_class` or `name` is NULL, a
     * value does not fit its field, or `instance_size` is not 0 and smaller
     * than the instance size of the base class.
     */
    bool lvgl_sys_obj_class_init(lv_obj_class_t * class_p, size_t capacity,
                                 const lvgl_sys_obj_class_descriptor_t * descriptor);

    /** Bytes of an instance of `class_p`: its `instance_size`, or that of
     *  the nearest base class that sets one. */
    uint32_t lvgl_sys_obj_class_instance_size(const lv_obj_class_t * class_p);

#if LV_USE_ROLLER
    /** Built-in descriptor for the roller's internal label. */
    extern const lv_obj_class_t lv_roller_label_class;
#endif

#if LV_USE_MSGBOX
    /** Built-in descriptor for the backdrop `lv_msgbox_create(NULL)` makes
     *  on the top layer and `lv_msgbox_close` deletes with the box. */
    extern const lv_obj_class_t lv_msgbox_backdrop_class;
#endif

#if LV_USE_MENU
    /** Parts of a menu that LVGL caches in the widget. */
    typedef enum {
        LVGL_SYS_MENU_PART_STORAGE,
        LVGL_SYS_MENU_PART_MAIN,
        LVGL_SYS_MENU_PART_MAIN_HEADER,
        LVGL_SYS_MENU_PART_MAIN_HEADER_BACK_BUTTON,
        LVGL_SYS_MENU_PART_MAIN_HEADER_TITLE,
        LVGL_SYS_MENU_PART_SIDEBAR,
        LVGL_SYS_MENU_PART_SIDEBAR_HEADER,
        LVGL_SYS_MENU_PART_SIDEBAR_HEADER_BACK_BUTTON,
        LVGL_SYS_MENU_PART_SIDEBAR_HEADER_TITLE,
    } lvgl_sys_menu_part_t;

    /** A cached part of `menu`, without the deprecation log of the public
     *  getters. Sidebar parts are NULL unless a sidebar is shown:
     *  `lv_menu_set_sidebar_page(menu, NULL)` deletes the sidebar but leaves
     *  the cached pointers dangling. NULL for an unknown part. */
    lv_obj_t * lvgl_sys_menu_part(const lv_obj_t * menu, lvgl_sys_menu_part_t part);
#endif

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /*LVGL_API*/

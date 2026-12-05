/*
 * 柠檬影视库内核 C 接口（docs/api.md）。
 * 所有调用都是「方法名 + JSON 参数 → JSON 结果」，线程安全；会访问网络的方法会阻塞，界面请在后台线程调用。
 * 返回的字符串都要用 ltv_free 释放。
 */
#ifndef LEMON_TVS_H
#define LEMON_TVS_H

#ifdef __cplusplus
extern "C" {
#endif

/* 事件回调：event_json 只在回调期间有效；回调发生在内核的工作线程上，界面要自己切回主线程。 */
typedef void (*ltv_event_cb)(const char *event_json, void *ctx);

/* 初始化。data_dir 传 NULL 用系统默认目录。返回 {"ok":true,"result":{...app.info...}} 或 {"ok":false,"error":"..."} */
char *ltv_init(const char *data_dir);

/* 调用一个方法。params_json 可为 NULL（等同 "{}"）。返回 {"ok":true,"result":...} 或 {"ok":false,"error":"..."} */
char *ltv_call(const char *method, const char *params_json);

/* 释放 ltv_init / ltv_call 返回的字符串 */
void ltv_free(char *s);

/* 设置事件回调（传 NULL 取消） */
void ltv_set_event_callback(ltv_event_cb cb, void *ctx);

/* 内核版本，静态字符串，不要释放 */
const char *ltv_version(void);

#ifdef __cplusplus
}
#endif

#endif

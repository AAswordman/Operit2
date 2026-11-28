#ifndef RUNNER_OPERIT_APP_IDENTITY_H_
#define RUNNER_OPERIT_APP_IDENTITY_H_

#ifdef OPERIT_DEBUG_VARIANT
#define OPERIT_APP_NAME "Operit2 Debug"
#define OPERIT_APP_USER_MODEL_ID "app.operit.operit2.debug"
#define OPERIT_URI_SCHEME "operit2-debug"
#define OPERIT_PLUGIN_SDK_INSTANCE "debug"
#define OPERIT_DEBUG_ENV_VALUE "1"
#else
#define OPERIT_APP_NAME "Operit2"
#define OPERIT_APP_USER_MODEL_ID "app.operit.operit2"
#define OPERIT_URI_SCHEME "operit2"
#define OPERIT_PLUGIN_SDK_INSTANCE ""
#define OPERIT_DEBUG_ENV_VALUE "0"
#endif

#define OPERIT_WIDEN_LITERAL(value) L##value
#define OPERIT_WIDEN(value) OPERIT_WIDEN_LITERAL(value)

#endif

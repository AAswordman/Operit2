/* Validates the 64-bit Rust HUKS ABI assumptions against the actual SDK. */
#include <stddef.h>
#include <huks/native_huks_api.h>
#include <huks/native_huks_param.h>
_Static_assert(sizeof(struct OH_Huks_Result) == 24, "HUKS result ABI");
_Static_assert(sizeof(struct OH_Huks_Blob) == 16, "HUKS blob ABI");
_Static_assert(sizeof(struct OH_Huks_Param) == 24, "HUKS parameter ABI");
_Static_assert(offsetof(struct OH_Huks_Param, blob) == 8, "HUKS parameter union ABI");
_Static_assert(offsetof(struct OH_Huks_Result, errorMsg) == 8, "HUKS result message ABI");
_Static_assert(offsetof(struct OH_Huks_Result, data) == 16, "HUKS result data ABI");
_Static_assert(offsetof(struct OH_Huks_Blob, data) == 8, "HUKS blob data ABI");
_Static_assert(_Alignof(struct OH_Huks_Param) == 8, "HUKS parameter alignment");
_Static_assert(OH_HUKS_TAG_ALGORITHM == (2u << 28 | 1u), "algorithm tag");
_Static_assert(OH_HUKS_TAG_PURPOSE == (2u << 28 | 2u), "purpose tag");
_Static_assert(OH_HUKS_TAG_KEY_SIZE == (2u << 28 | 3u), "key size tag");
_Static_assert(OH_HUKS_TAG_PADDING == (2u << 28 | 5u), "padding tag");
_Static_assert(OH_HUKS_TAG_BLOCK_MODE == (2u << 28 | 6u), "block mode tag");
_Static_assert(OH_HUKS_TAG_ASSOCIATED_DATA == (5u << 28 | 8u), "AAD tag");
_Static_assert(OH_HUKS_TAG_NONCE == (5u << 28 | 9u), "nonce tag");
_Static_assert(OH_HUKS_TAG_AE_TAG == (5u << 28 | 10009u), "authentication tag");
_Static_assert(OH_HUKS_ALG_AES == 20 && OH_HUKS_AES_KEY_SIZE_256 == 256, "AES-256");
_Static_assert(OH_HUKS_MODE_GCM == 32 && OH_HUKS_PADDING_NONE == 0, "GCM mode");
_Static_assert(OH_HUKS_KEY_PURPOSE_ENCRYPT == 1 && OH_HUKS_KEY_PURPOSE_DECRYPT == 2, "key purposes");
_Static_assert(OH_HUKS_AE_NONCE_LEN == 12 && OH_HUKS_AE_TAG_LEN == 16, "nonce and tag sizes");
_Static_assert(OH_HUKS_ERR_CODE_ITEM_NOT_EXIST == 12000011, "missing key error");

typedef struct OH_Huks_Result (*param_init_t)(struct OH_Huks_ParamSet **);
typedef struct OH_Huks_Result (*param_add_t)(struct OH_Huks_ParamSet *, const struct OH_Huks_Param *, uint32_t);
typedef void (*param_free_t)(struct OH_Huks_ParamSet **);
typedef struct OH_Huks_Result (*key_exists_t)(const struct OH_Huks_Blob *, const struct OH_Huks_ParamSet *);
typedef struct OH_Huks_Result (*key_generate_t)(const struct OH_Huks_Blob *, const struct OH_Huks_ParamSet *, struct OH_Huks_ParamSet *);
typedef struct OH_Huks_Result (*session_init_t)(const struct OH_Huks_Blob *, const struct OH_Huks_ParamSet *, struct OH_Huks_Blob *, struct OH_Huks_Blob *);
typedef struct OH_Huks_Result (*session_finish_t)(const struct OH_Huks_Blob *, const struct OH_Huks_ParamSet *, const struct OH_Huks_Blob *, struct OH_Huks_Blob *);
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_InitParamSet), param_init_t), "init params signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_AddParams), param_add_t), "add params signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_BuildParamSet), param_init_t), "build params signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_FreeParamSet), param_free_t), "free params signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_IsKeyItemExist), key_exists_t), "key lookup signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_GenerateKeyItem), key_generate_t), "generate key signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_InitSession), session_init_t), "session init signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_FinishSession), session_finish_t), "session finish signature");
_Static_assert(__builtin_types_compatible_p(__typeof__(&OH_Huks_AbortSession), key_exists_t), "session abort signature");

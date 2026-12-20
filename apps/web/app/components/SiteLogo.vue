<script setup lang="ts">
const props = defineProps<{
  url?: string | null
}>()

const failed = ref(false)
const imageRef = ref<HTMLImageElement | null>(null)

function hideUnavailableImage() {
  const image = imageRef.value
  if (image?.complete && image.naturalWidth === 0)
    failed.value = true
}

onMounted(hideUnavailableImage)

watch(() => props.url, async () => {
  failed.value = false
  await nextTick()
  hideUnavailableImage()
})
</script>

<template>
  <img
    v-if="props.url?.trim() && !failed"
    ref="imageRef"
    class="site-logo"
    :src="props.url.trim()"
    alt=""
    width="32"
    height="32"
    decoding="async"
    aria-hidden="true"
    @error="failed = true"
  >
</template>

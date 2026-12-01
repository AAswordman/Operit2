package com.mediadevkit.fvp;

import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.inOrder;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.times;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.verifyNoMoreInteractions;
import static org.mockito.Mockito.when;

import android.view.Surface;
import io.flutter.view.TextureRegistry.SurfaceProducer;
import org.junit.Before;
import org.junit.Test;
import org.mockito.InOrder;

/** Exercises Surface ownership without loading codecs or starting a Flutter engine. */
public class FvpPluginTest {
  private SurfaceProducer producer;
  private FvpPlugin.SurfaceBinding binding;
  private Surface first;
  private FvpPlugin.TextureSurface texture;

  /** Supplies a Flutter-managed Surface independently of manifest renderer settings. */
  @Before
  public void setUp() {
    producer = mock(SurfaceProducer.class);
    binding = mock(FvpPlugin.SurfaceBinding.class);
    first = mock(Surface.class);
    when(producer.id()).thenReturn(42L);
    when(producer.getSurface()).thenReturn(first);
    when(binding.attach(eq(42L), any(Surface.class))).thenReturn(true);
    texture = new FvpPlugin.TextureSurface(producer, binding, 1920, 1080);
  }

  /** Attaches the initial Surface once even if availability is reported again. */
  @Test
  public void initialAvailabilityDoesNotRecreateTheDecoder() {
    verify(producer).setSize(1920, 1080);
    verify(producer).setCallback(texture);
    assertTrue(texture.attach());
    texture.onSurfaceAvailable();
    verify(binding, times(1)).attach(42L, first);
    verifyNoMoreInteractions(binding);
  }

  /** Stops the old codec before accepting a replacement Surface with the same texture ID. */
  @Test
  public void cleanupAndRecreationPreserveReceiverOwnership() {
    final Surface replacement = mock(Surface.class);
    assertTrue(texture.attach());
    texture.onSurfaceCleanup();
    texture.onSurfaceCleanup();
    when(producer.getSurface()).thenReturn(replacement);
    texture.onSurfaceAvailable();
    texture.onSurfaceAvailable();

    final InOrder order = inOrder(binding);
    order.verify(binding).attach(42L, first);
    order.verify(binding).suspend(42L);
    order.verify(binding).attach(42L, replacement);
    order.verifyNoMoreInteractions();
    verify(producer, never()).release();
  }

  /** Closes a suspended receiver and rejects queued callbacks after texture release. */
  @Test
  public void closeAfterCleanupReleasesReceiverAndTextureExactlyOnce() {
    assertTrue(texture.attach());
    texture.onSurfaceCleanup();
    texture.close();
    texture.onSurfaceAvailable();
    texture.onSurfaceCleanup();
    texture.close();
    assertFalse(texture.attach());

    final InOrder order = inOrder(binding, producer);
    order.verify(binding).attach(42L, first);
    order.verify(binding).suspend(42L);
    order.verify(producer).setCallback(null);
    order.verify(binding).close(42L);
    order.verify(producer).release();
    verify(binding, times(1)).attach(42L, first);
    verify(binding, times(1)).close(42L);
    verify(producer, times(1)).release();
  }

  /** Releases partially initialized resources when native attachment is rejected. */
  @Test
  public void failedAttachmentStillReleasesReceiverBeforeTexture() {
    when(binding.attach(42L, first)).thenReturn(false);
    assertFalse(texture.attach());
    texture.close();

    final InOrder order = inOrder(binding, producer);
    order.verify(binding).attach(42L, first);
    order.verify(producer).setCallback(null);
    order.verify(binding).close(42L);
    order.verify(producer).release();
    verify(binding, never()).suspend(42L);
  }
}
